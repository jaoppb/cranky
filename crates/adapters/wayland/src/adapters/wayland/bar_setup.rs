//! A bar's layer surface: which outputs get one, how it is opened, and the
//! geometry it reserves on its output.
use super::bar_backdrop::{
    Backdrop, BackdropNeed, BackdropPlace, BackdropSource, backdrop_layer, log_backdrop_failed,
    log_no_viewporter,
};
use super::bar_canvas::BarCanvas;
use super::bar_fade::BarFade;
use super::bar_geometry::{BarGeometry, ExclusiveEdge, physical_size};
use super::bar_resize::ResizeState;
use super::bar_sizing::BarSizing;
use super::focus::monitor_focus;
use super::input_region::BarInput;
use super::state::{WaylandState, blank_buffer, bound_global};
use super::types::{ConfigureGate, Resume, WaylandBar, WaylandOutputInfo};
use crate::adapters::shm::ShmSource;
use crate::ports::DisplayServerError;
use cranky_config::domain::{BarConfig, BarLayer, DismissTrigger, Visibility, accepts_output};
use std::collections::HashMap;
use tracing::{debug, warn};
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_output::WlOutput, wl_surface::WlSurface,
};
use wayland_client::{Proxy, QueueHandle};
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
};

/// The bar an output is about to get: the bar and the output, its name and scale, the layer it is
/// on and its geometry.
struct BarSpec {
    bar: BarConfig,
    output: WlOutput,
    name: String,
    scale: i32,
    layer: Layer,
    geometry: BarGeometry,
    visibility: Visibility,
    /// Whether the surface is to be shown from the start.
    first: Visibility,
    /// Whether the bar, or a rule of it, lists `click_outside`: asked of the unresolved bar.
    backdrop: BackdropNeed,
}

/// The globals a bar is opened from.
struct BarGlobals<'a> {
    compositor: &'a WlCompositor,
    layer_shell: &'a ZwlrLayerShellV1,
    viewporter: Option<&'a WpViewporter>,
    shm: ShmSource<'a>,
}

impl WaylandState {
    /// Opens every bar an output accepts and has not got yet, outputs in turn: first the backdrops
    /// of the output's bars, then the bars, each by ascending `order` then name, so the compositor
    /// stacks every backdrop under every bar and reserves their zones in that order.
    ///
    /// An output that already has a bar and is missing another has all its bars opened again: a
    /// backdrop created now would sit above the bars it already has.
    pub(crate) fn create_bars(
        &mut self,
        queue_handle: &QueueHandle<Self>,
    ) -> Result<(), DisplayServerError> {
        self.destroy_bars_of_incomplete_outputs();
        for specs in self.missing_bars() {
            let opened = self.bar_globals()?.open_output(&specs, queue_handle)?;
            self.adopt(&specs, opened);
        }
        Ok(())
    }

    /// Keeps the `opened` bars of `specs` and publishes the scale of their output.
    fn adopt(&mut self, specs: &[BarSpec], opened: Vec<WaylandBar>) {
        for (spec, bar) in specs.iter().zip(opened) {
            self.bars.push(bar);
            self.publish_scale(&spec.name, spec.scale);
        }
    }

    /// Destroys the bars of every output that has some and lacks another, so `create_bars` opens
    /// them all again in creation order.
    fn destroy_bars_of_incomplete_outputs(&mut self) {
        let config = self.hub.config_rx().borrow().clone();
        let incomplete: Vec<String> = self
            .outputs
            .iter()
            .filter(|info| !info.name.is_empty())
            .filter(|info| self.bars.iter().any(|bar| bar.output_name == info.name))
            .filter(|info| {
                let bars = config.bars().in_creation_order();
                bars.into_iter().any(|bar| self.is_missing(bar, info))
            })
            .map(|info| info.name.clone())
            .collect();
        for name in incomplete {
            log_reopening(&name);
            self.destroy_bars_on(&name);
        }
    }

    /// The bars that outputs accept and have not got, one list per output with any, each in the
    /// order its bars are opened.
    fn missing_bars(&self) -> Vec<Vec<BarSpec>> {
        let config = self.hub.config_rx().borrow().clone();
        let named = self.outputs.iter().filter(|info| !info.name.is_empty());
        named
            .map(|info| {
                let bars = config.bars().in_creation_order();
                let focus = monitor_focus(&self.hub, &info.name);
                bars.into_iter()
                    .filter(|bar| self.is_missing(bar, info))
                    .map(|bar| (backdrop_need(bar), bar.resolve(&info.name, focus)))
                    .map(|(need, resolved)| self.spec_for(resolved.bar(), info).wanting(need))
                    .collect::<Vec<_>>()
            })
            .filter(|specs| !specs.is_empty())
            .collect()
    }

    /// The surface `bar` gets on `info`'s output, starting in the state the bar states ask for.
    fn spec_for(&self, bar: &BarConfig, info: &WaylandOutputInfo) -> BarSpec {
        let version = self.layer_shell.as_ref().map_or(0, Proxy::version);
        let mut spec = BarSpec::new(bar, info, version);
        spec.visibility = self.desired_visibility(bar, &info.name);
        spec.first = self.first_visibility(bar, &info.name);
        spec
    }

    /// Whether `bar` accepts `info`'s output and has no surface on it yet.
    fn is_missing(&self, bar: &BarConfig, info: &WaylandOutputInfo) -> bool {
        accepts_output(bar.monitors(), &info.name)
            && self.bar_position(bar.name(), &info.name).is_none()
    }

    fn bar_globals(&self) -> Result<BarGlobals<'_>, DisplayServerError> {
        Ok(BarGlobals {
            compositor: bound_global(self.compositor.as_ref(), "Compositor")?,
            layer_shell: bound_global(self.layer_shell.as_ref(), "Layer shell")?,
            viewporter: self.outputs.viewporter.as_ref(),
            shm: ShmSource::new(
                bound_global(self.shm.as_ref(), "SHM")?,
                self.app_env.xdg_runtime_dir().as_path(),
            ),
        })
    }
}

impl BarSpec {
    /// This spec with the backdrop `need` says.
    const fn wanting(mut self, need: BackdropNeed) -> Self {
        self.backdrop = need;
        self
    }

    /// The surface `bar` gets on `info`'s output, on a layer shell of `shell_version`.
    fn new(bar: &BarConfig, info: &WaylandOutputInfo, shell_version: u32) -> Self {
        Self {
            bar: bar.clone(),
            output: info.output.clone(),
            name: info.name.clone(),
            scale: info.scale,
            layer: layer_of(bar.layer()),
            geometry: BarGeometry::from_bar_sized(bar, shell_version, &sizing_on(info)),
            visibility: bar.visible(),
            first: bar.visible(),
            backdrop: BackdropNeed::None,
        }
    }
}

impl BarGlobals<'_> {
    /// Opens the bars `specs` of one output: every backdrop first, then every bar, in order.
    fn open_output(
        &self,
        specs: &[BarSpec],
        queue_handle: &QueueHandle<WaylandState>,
    ) -> Result<Vec<WaylandBar>, DisplayServerError> {
        let backdrops: Vec<Option<Backdrop>> = specs
            .iter()
            .map(|spec| self.open_backdrop(spec, queue_handle))
            .collect();
        specs
            .iter()
            .zip(backdrops)
            .map(|(spec, backdrop)| {
                log_creating(spec);
                let bar = self.open_bar((spec, backdrop), queue_handle);
                log_caveats(spec);
                bar
            })
            .collect()
    }

    /// Opens `spec`'s bar, not configured yet, with the `backdrop` opened for it before any bar of
    /// its output.
    fn open_bar(
        &self,
        (spec, backdrop): (&BarSpec, Option<Backdrop>),
        queue_handle: &QueueHandle<WaylandState>,
    ) -> Result<WaylandBar, DisplayServerError> {
        let (surface, layer_surface) = self.open_layer_surface(spec, queue_handle);
        let size = spec.geometry.initial_size();
        Ok(WaylandBar {
            bar_name: spec.bar.name().clone(),
            output_name: spec.name.clone(),
            surface,
            layer_surface,
            shm_buffer: blank_buffer(self.shm, physical_size(size, spec.scale), queue_handle)?,
            width: size.width(),
            height: size.height(),
            geometry: spec.geometry,
            layer: spec.bar.layer(),
            skipped_rules: Vec::new(),
            scale: spec.scale,
            canvas: self.canvas_of(spec, queue_handle),
            configure: ConfigureGate::Pending,
            visibility: spec.visibility,
            held: HashMap::new(),
            resume: Resume::Nothing,
            slide: None,
            resize: ResizeState::default(),
            unconfirmed: super::bar_wait::Unconfirmed::default(),
            backdrop,
            fade: BarFade::default(),
        })
    }

    /// An empty canvas holding its modules and taking the pointer as `spec`'s bar says.
    fn canvas_of(&self, spec: &BarSpec, queue_handle: &QueueHandle<WaylandState>) -> BarCanvas {
        let compositor = self.compositor.clone();
        let input = BarInput::new(spec.bar.input(), compositor, queue_handle.clone());
        BarCanvas::new(spec.bar.paint(), input).expecting(spec.first)
    }

    /// The backdrop `spec`'s bar gets, whether or not it lists `click_outside` now, so a later
    /// config can map it without a backdrop created above the bars; it is asked to map when the bar
    /// starts shown and lists `click_outside` now. A bar whose backdrop cannot be had still opens,
    /// without it, and says so when the bar ever lists `click_outside`.
    fn open_backdrop(
        &self,
        spec: &BarSpec,
        queue_handle: &QueueHandle<WaylandState>,
    ) -> Option<Backdrop> {
        let mut backdrop = self
            .build_backdrop(spec, queue_handle)
            .inspect_err(|lack| report_lack(spec, lack))
            .ok()?;
        let listed = spec.bar.dismiss().contains(&DismissTrigger::ClickOutside);
        if listed && spec.visibility == Visibility::Shown {
            backdrop.request_map();
        }
        Some(backdrop)
    }

    /// A backdrop on `spec`'s output, on the layer its bar's layer gives it, nothing committed.
    fn build_backdrop(
        &self,
        spec: &BarSpec,
        queue_handle: &QueueHandle<WaylandState>,
    ) -> Result<Backdrop, Lack> {
        let viewporter = self.viewporter.ok_or(Lack::Viewporter)?;
        let source = BackdropSource {
            compositor: self.compositor,
            layer_shell: self.layer_shell,
            viewporter,
            shm: self.shm,
        };
        let place = BackdropPlace {
            output: Some(&spec.output),
            layer: backdrop_layer(spec.layer),
        };
        Backdrop::open(&source, &place, queue_handle).map_err(Lack::Failed)
    }

    /// A surface at `spec`'s scale with a layer surface on `spec`'s layer,
    /// placed and sized as its geometry says, and committed.
    fn open_layer_surface(
        &self,
        spec: &BarSpec,
        queue_handle: &QueueHandle<WaylandState>,
    ) -> (WlSurface, ZwlrLayerSurfaceV1) {
        let surface = self.compositor.create_surface(queue_handle, ());
        surface.set_buffer_scale(spec.scale);
        let layer_surface = self.layer_shell.get_layer_surface(
            &surface,
            Some(&spec.output),
            spec.layer,
            "cranky".to_string(),
            queue_handle,
            (),
        );
        spec.geometry.apply(&layer_surface);
        surface.commit();
        (surface, layer_surface)
    }
}

/// Why a bar has no backdrop.
enum Lack {
    /// The compositor has no `wp_viewporter`.
    Viewporter,
    /// The backdrop's shared memory could not be allocated.
    Failed(DisplayServerError),
}

/// Warns that `spec`'s bar has no backdrop, when a press outside it is meant to hide it.
fn report_lack(spec: &BarSpec, lack: &Lack) {
    if spec.backdrop != BackdropNeed::Wanted {
        return;
    }
    match lack {
        Lack::Viewporter => log_no_viewporter(&spec.name),
        Lack::Failed(error) => log_backdrop_failed(&spec.name, error),
    }
}

/// Whether `bar`, or a rule of it, lists `click_outside` in `dismiss`.
fn backdrop_need(bar: &BarConfig) -> BackdropNeed {
    if bar.ever_dismisses_on(DismissTrigger::ClickOutside) {
        BackdropNeed::Wanted
    } else {
        BackdropNeed::None
    }
}

/// The layer-shell layer a bar on `layer` is drawn on.
pub(super) const fn layer_of(layer: BarLayer) -> Layer {
    match layer {
        BarLayer::Background => Layer::Background,
        BarLayer::Bottom => Layer::Bottom,
        BarLayer::Top => Layer::Top,
        BarLayer::Overlay => Layer::Overlay,
    }
}

/// What `bar`'s size depends on while it opens on `info`'s output: the output's logical size,
/// and no measure of its content yet.
fn sizing_on(info: &WaylandOutputInfo) -> BarSizing {
    BarSizing::new(None, info.extent.size(info.scale))
}

/// Logs the bar about to be opened on `spec`'s output.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_creating(spec: &BarSpec) {
    debug!(
        "Creating bar {} for output: {} (scale: {}, geometry: {:?})",
        spec.bar.name().as_str(),
        spec.name,
        spec.scale,
        spec.geometry
    );
}

/// Logs that the bars of output `name` are opened again, because one was added to an output that
/// already had some.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_reopening(name: &str) {
    debug!(
        "Output {name} gets a new bar: opening its bars again so every backdrop stays under them"
    );
}

/// Warns about what `spec`'s bar asks for and cannot have: an exclusive zone a layer shell older
/// than version 5 cannot place, and keyboard focus one older than version 4 cannot give.
fn log_caveats(spec: &BarSpec) {
    if spec.geometry.exclusive_edge() == ExclusiveEdge::Unsupported {
        log_unreserved_zone(spec);
    }
    if BarGeometry::keyboard_fell_back(&spec.bar, spec.geometry.shell_version()) {
        log_keyboard_fallback(spec);
    }
}

/// Logs that `spec`'s bar reserves no space, because its corner alignment
/// needs a layer shell of version 5.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unreserved_zone(spec: &BarSpec) {
    warn!(
        "bar on {} reserves no space: aligning to a corner needs zwlr_layer_shell_v1 version 5, found {}",
        spec.name,
        spec.geometry.shell_version()
    );
}

/// Logs that `spec`'s bar asks for `keyboard = "on_demand"`, which a layer shell older than
/// version 4 does not have, so the bar gets no keyboard focus.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_keyboard_fallback(spec: &BarSpec) {
    warn!(
        "bar on {} asks for keyboard = \"on_demand\", which needs zwlr_layer_shell_v1 version 4, found {}: using \"none\"",
        spec.name,
        spec.geometry.shell_version()
    );
}
