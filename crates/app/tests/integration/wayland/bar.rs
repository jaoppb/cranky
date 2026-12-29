//! The real `WaylandAdapter` on the headless sway, driven the way
//! `CrankyApp::run` drives it: flush, wait for events, dispatch.

use super::sway::{Rgb, Screenshot};
use crate::support::{Context, Outcome, within};
use cranky_config::domain::{Config, Visibility};
use cranky_env::domain::{
    AppEnvironment, BaseDirectories, CrankyConfigDir, RustLog, XdgDirs, XdgRuntimeDir, XdgStateHome,
};
use cranky_events::core::PointerMessage;
use cranky_events::signals::{BarSite, BarState, BarStatesMap, SignalHub};
use cranky_module_runtime::ports::SurfaceManagerPort;
use cranky_primitives::geometry::{Position, Rect, Scale, Size};
use cranky_primitives::render::{ModuleFrame, PlacedBuffer, RenderBuffer};
use cranky_primitives::{BarName, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::{
    DisplayCommand, FloatingKind, PopupTarget, ShowFloating,
};
use cranky_wayland::adapters::wayland::{WaylandAdapter, WaylandSurfaceManager};
use cranky_wayland::ports::DisplayServerPort;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

/// The only output of the headless sway.
pub(crate) const OUTPUT: &str = "HEADLESS-1";

/// Width of that output in pixels.
pub(crate) const OUTPUT_WIDTH: u32 = 1280;

/// Height of that output in pixels.
pub(crate) const OUTPUT_HEIGHT: u32 = 720;

/// One pixel a screenshot must show: its `(x, y)` and its colour.
pub(crate) type Probe = ((usize, usize), Rgb);

/// Where a root module paints: the bar it is the root of and the output.
pub(crate) struct Frame {
    bar: BarName,
    module: ModuleId,
    output: String,
}

impl Frame {
    /// The root `module` of `bar`, painting on the sandbox's output.
    pub(crate) fn root(bar: BarName, module: ModuleId) -> Self {
        Self::root_on(bar, module, OUTPUT)
    }

    /// The root `module` of `bar`, painting on `output`.
    pub(crate) fn root_on(bar: BarName, module: ModuleId, output: &str) -> Self {
        Self {
            bar,
            module,
            output: output.to_string(),
        }
    }
}

pub(crate) struct Bar {
    adapter: WaylandAdapter,
    manager: WaylandSurfaceManager,
    hub: Arc<SignalHub>,
    commands: mpsc::Receiver<DisplayCommand>,
    renders_requested: usize,
}

/// An environment whose directories all lie under `dir`.
fn environment_at(dir: PathBuf) -> Arc<AppEnvironment> {
    Arc::new(AppEnvironment::new(
        BaseDirectories::new(XdgDirs::new(
            XdgStateHome::new(dir.clone()),
            CrankyConfigDir::new(dir.join(".config/cranky")),
            XdgRuntimeDir::new(dir),
        )),
        RustLog::new(String::new()),
        None,
    ))
}

impl Bar {
    /// Connects through the environment, exactly as `main` does.
    pub(crate) fn connect() -> Outcome<Self> {
        Self::connect_with(Config::default())
    }

    /// Connects as `connect` does, with `config` as the configuration.
    pub(crate) fn connect_with(config: Config) -> Outcome<Self> {
        let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .context("XDG_RUNTIME_DIR is not set")?;
        let env = environment_at(runtime_dir);
        let hub = Arc::new(SignalHub::new(config));
        let (sender, commands) = mpsc::channel(64);
        let (adapter, manager) =
            WaylandAdapter::new(Arc::clone(&hub), sender, env).context("connect to sway")?;
        Ok(Self {
            adapter,
            manager,
            hub,
            commands,
            renders_requested: 0,
        })
    }

    /// Height the bar asks for, from the default configuration.
    pub(crate) fn height() -> u32 {
        Config::default().bars().running().height().value()
    }

    fn height_pixels() -> Outcome<usize> {
        usize::try_from(Self::height()).context("bar height")
    }

    /// How many times the adapter asked for a render (once per configure).
    pub(crate) const fn renders_requested(&self) -> usize {
        self.renders_requested
    }

    /// The scale the adapter published for the output, once it knows it.
    pub(crate) fn scale(&self) -> Option<Scale> {
        self.scale_on(OUTPUT)
    }

    /// The scale the adapter published for `output`, while it has bars there.
    pub(crate) fn scale_on(&self, output: &str) -> Option<Scale> {
        self.hub
            .monitor_scales_rx()
            .borrow()
            .get(&MonitorId::new(output))
            .copied()
    }

    /// The logical size the adapter published for the output, once it knows it.
    pub(crate) fn size(&self) -> Option<Size> {
        self.size_on(OUTPUT)
    }

    /// The logical size the adapter published for `output`, once it knows it.
    pub(crate) fn size_on(&self, output: &str) -> Option<Size> {
        self.hub
            .monitor_sizes_rx()
            .borrow()
            .get(&MonitorId::new(output))
            .copied()
    }

    /// Turns the loop through one round trip with sway, so what was painted has been committed
    /// and mapped by the time it returns.
    pub(crate) async fn settle(&mut self) -> Outcome {
        let shot = std::pin::pin!(Screenshot::take());
        self.while_taking(shot).await.map(|_| ())
    }

    /// Everything sent to a module's queue from now on, as the module would see it.
    pub(crate) fn tap(&self) -> mpsc::UnboundedReceiver<PointerMessage> {
        self.hub.pointer_router().tap()
    }

    /// Opens a popup of `module` on `output`, anchored at its top-left corner, as the app would
    /// when the module asks for one.
    pub(crate) fn open_popup(&mut self, module: ModuleId, output: &str) -> Outcome {
        let target = PopupTarget::new(module, MonitorId::new(output));
        let size = Size::new(40, 40);
        let buffer = RenderBuffer::new([0, 0, 0, 255].repeat(1600), size);
        let anchor = Rect::new(Position::new(0, 0), Size::new(10, 10));
        let show = ShowFloating::new(FloatingKind::Popup(target), buffer, size)
            .with_monitor_id(Some(MonitorId::new(output)))
            .with_anchor_rect(Some(anchor));
        self.adapter
            .show_floating_surface(show)
            .context("open a popup")
    }

    /// One turn of the app's loop: flush, then either socket events or a
    /// command the adapter sent back.
    async fn turn(&mut self) -> Outcome {
        self.show_surfaces()?;
        self.adapter.flush().context("flush")?;
        tokio::select! {
            waited = self.adapter.wait_for_events() => {
                waited.context("wait_for_events")?;
                self.adapter.dispatch_pending().context("dispatch_pending")?;
            }
            Some(command) = self.commands.recv() => {
                if command == DisplayCommand::RequestRender {
                    self.renders_requested = self.renders_requested.saturating_add(1);
                }
            }
        }
        Ok(())
    }

    /// Publishes every surface on every output as shown, as the app does once their content is
    /// measured, and lets the adapter map them.
    fn show_surfaces(&mut self) -> Outcome {
        let states = self.all_shown();
        let changed = self.hub.bars_tx().send_if_modified(|published| {
            let differs = *published != states;
            published.clone_from(&states);
            differs
        });
        if changed {
            self.adapter
                .dispatch_pending()
                .context("dispatch_pending")?;
        }
        Ok(())
    }

    fn all_shown(&self) -> BarStatesMap {
        let scales = self.hub.monitor_scales_rx().borrow().clone();
        let config = self.hub.config_rx().borrow().clone();
        let shown = BarState::new(Visibility::Shown);
        let sites = config.bars().iter().flat_map(|bar| {
            let site = |output: &MonitorId| BarSite::new(bar.name().clone(), output.clone());
            scales.keys().map(site)
        });
        sites.map(|site| (site, shown)).collect()
    }

    /// Runs the loop until `done` holds, or fails at the deadline.
    pub(crate) async fn drive_until(
        &mut self,
        what: &str,
        done: impl Fn(&Self) -> bool + Send + Sync,
    ) -> Outcome {
        within(what, self.turns_until(done)).await?
    }

    /// Turns the loop until `done` holds, then flushes the requests it made.
    async fn turns_until(&mut self, done: impl Fn(&Self) -> bool + Send + Sync) -> Outcome {
        while !done(self) {
            self.turn().await?;
        }
        self.adapter.flush().context("flush")
    }

    /// Runs the loop until sway has configured the bar's layer surface.
    pub(crate) async fn until_configured(&mut self) -> Outcome {
        self.drive_until("the layer surface to be configured", |bar| {
            bar.renders_requested > 0
        })
        .await
    }

    /// Submits a bar-sized buffer of one colour, as the root module would.
    /// Only the notify channel tells the loop about it: no socket traffic.
    pub(crate) fn paint(&self, colour: Rgb) -> Outcome {
        self.paint_sized(colour, Size::new(OUTPUT_WIDTH, Self::height()))
    }

    /// Submits a buffer of `size` and one colour, as the root module would.
    pub(crate) fn paint_sized(&self, colour: Rgb, size: Size) -> Outcome {
        let main = Frame::root(BarName::main(), ModuleId::new(1));
        self.paint_frame(&main, (colour, size))
    }

    /// Submits a buffer of `size` and one colour, as the root of `frame`'s bar would.
    pub(crate) fn paint_frame(&self, frame: &Frame, paint: (Rgb, Size)) -> Outcome {
        let ([red, green, blue], size) = paint;
        let pixels = size
            .width()
            .checked_mul(size.height())
            .and_then(|pixels| usize::try_from(pixels).ok())
            .context("the buffer size overflows")?;
        // Premultiplied ARGB8888, little endian.
        let buffer = RenderBuffer::new([blue, green, red, 255].repeat(pixels), size);
        let placed = PlacedBuffer::new(Position::new(0, 0), buffer);
        let painted = ModuleFrame::new(frame.module, MonitorId::new(&frame.output), placed);
        self.manager
            .submit_buffer(painted.with_bar(frame.bar.clone()));
        Ok(())
    }

    /// Runs the loop until a screenshot shows `colour` across the bar and
    /// not below it. A screenshot is a round trip through sway, not a sleep,
    /// and the loop keeps turning while each one is taken.
    pub(crate) async fn until_on_screen(&mut self, colour: Rgb) -> Outcome {
        within(
            "the bar colour to be on screen",
            self.screenshots_until(colour),
        )
        .await?
    }

    /// Runs the loop until a screenshot shows `colour` down a bar `thickness`
    /// pixels wide at the left edge, and not beside it.
    pub(crate) async fn until_side_bar_on_screen(
        &mut self,
        colour: Rgb,
        thickness: usize,
    ) -> Outcome {
        within(
            "the side bar colour to be on screen",
            self.side_screenshots_until(colour, thickness),
        )
        .await?
    }

    /// Runs the loop until a screenshot has every `((x, y), colour)` probe on screen.
    pub(crate) async fn until_probes_on_screen(&mut self, probes: &[Probe]) -> Outcome {
        within(
            "the probes to be on screen",
            self.screenshots_until_probes(probes),
        )
        .await?
    }

    /// Takes screenshots until one matches every probe.
    async fn screenshots_until_probes(&mut self, probes: &[Probe]) -> Outcome {
        while !self.screenshot_matches(probes).await? {}
        Ok(())
    }

    /// Takes one screenshot and reports whether it matches every probe.
    async fn screenshot_matches(&mut self, probes: &[Probe]) -> Outcome<bool> {
        let shot = std::pin::pin!(Screenshot::take());
        let taken = self.while_taking(shot).await?;
        let shown = probes
            .iter()
            .map(|&(point, colour)| taken.shows_at(point, colour))
            .collect::<Outcome<Vec<bool>>>()?;
        Ok(shown.into_iter().all(|matched| matched))
    }

    /// Takes screenshots until one shows `colour` on the side bar.
    async fn side_screenshots_until(&mut self, colour: Rgb, thickness: usize) -> Outcome {
        while !self.side_screenshot_shows(colour, thickness).await? {}
        Ok(())
    }

    /// Takes one screenshot and reports whether it shows `colour` on the side bar.
    async fn side_screenshot_shows(&mut self, colour: Rgb, thickness: usize) -> Outcome<bool> {
        let shot = std::pin::pin!(Screenshot::take());
        self.while_taking(shot)
            .await?
            .shows_side_bar(colour, thickness)
    }

    /// Takes screenshots, one after the other, until one shows `colour` on the bar.
    async fn screenshots_until(&mut self, colour: Rgb) -> Outcome {
        while !self.screenshot_shows(colour).await? {}
        Ok(())
    }

    /// Takes one screenshot and reports whether it shows `colour` on the bar.
    async fn screenshot_shows(&mut self, colour: Rgb) -> Outcome<bool> {
        let shot = std::pin::pin!(Screenshot::take());
        self.while_taking(shot)
            .await?
            .shows_bar(colour, Self::height_pixels()?)
    }

    /// Turns the loop until the screenshot `shot` is taken.
    async fn while_taking(
        &mut self,
        mut shot: std::pin::Pin<&mut (impl Future<Output = Outcome<Screenshot>> + Send)>,
    ) -> Outcome<Screenshot> {
        loop {
            tokio::select! {
                taken = &mut shot => return taken,
                turned = self.turn() => turned?,
            }
        }
    }
}
