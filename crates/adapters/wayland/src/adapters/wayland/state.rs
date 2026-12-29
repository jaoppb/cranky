//! The Wayland dispatch state: bound globals, outputs, bars, input devices and floating surfaces.
use super::cursor::PointerDevice;
use super::keyboard::KeyboardInput;
use super::pointer_grab::PointerGrab;
use super::types::{FloatingSurface, OutputList, WaylandBar};
use crate::adapters::shm::{ShmBuffer, ShmSource};
use crate::composite::CompositeLayers;
use crate::composite::PointerTarget;
use crate::ports::DisplayServerError;
use cranky_config::domain::{DismissTrigger, Edge, PopupConfig};
use cranky_env::domain::AppEnvironment;
use cranky_events::core::SurfaceKind;
use cranky_events::signals::{BarSite, BarStatesMap, SignalHub};
use cranky_primitives::geometry::{Scale, Size};
use cranky_primitives::{BarName, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::{DisplayCommand, FloatingKind};
use cranky_render::vdom::domain::UiCommand;
use std::collections::HashMap;
use std::sync::Arc;
use wayland_client::QueueHandle;
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_seat::WlSeat, wl_shm::WlShm, wl_subcompositor::WlSubcompositor,
    wl_surface::WlSurface,
};
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;

/// Everything the Wayland dispatchers share: the bound globals, the bars, the floating surfaces and the input state.
pub struct WaylandState {
    pub(crate) hub: Arc<SignalHub>,
    pub(crate) compositor: Option<WlCompositor>,
    pub(crate) subcompositor: Option<WlSubcompositor>,
    pub(crate) layer_shell: Option<ZwlrLayerShellV1>,
    pub(crate) xdg_wm_base: Option<XdgWmBase>,
    pub(crate) shm: Option<WlShm>,
    pub(crate) outputs: OutputList,
    pub(crate) bars: Vec<WaylandBar>,
    /// Follows the state of every bar, which the bars are mapped and unmapped to match.
    pub(crate) bars_rx: tokio::sync::watch::Receiver<BarStatesMap>,
    pub(crate) seat: Option<WlSeat>,
    pub(crate) pointer: PointerDevice,
    pub(crate) keyboard: KeyboardInput,

    pub(crate) command_tx: tokio::sync::mpsc::Sender<DisplayCommand>,
    /// Where a key that dismisses a bar asks the app to hide it; none until the adapter is given
    /// one, and then Escape only closes popups.
    pub(crate) ui_tx: Option<tokio::sync::mpsc::Sender<UiCommand>>,

    pub(crate) surface_to_id: HashMap<WlSurface, (ModuleId, MonitorId, SurfaceKind)>,
    pub(crate) pointer_surface: Option<WlSurface>,
    pub(crate) pointer_pos: (f64, f64),
    /// Where pointer events currently go: a `surface_to_id` entry, or a child
    /// composited into the floating surface under the pointer.
    pub(crate) pointer_target: Option<PointerTarget>,
    /// Buttons held on `pointer_target`, which stays fixed while any is.
    pub(crate) pointer_grab: PointerGrab,

    pub(crate) floating_surfaces: HashMap<FloatingKind, FloatingSurface>,
    /// Composite child frames that arrived before their floating surface
    /// existed; moved into its `layers` when it is created.
    pub(crate) pending_children: HashMap<FloatingKind, CompositeLayers>,
    pub(crate) last_button_serial: Option<cranky_events::core::PointerSerial>,
    pub(crate) app_env: Arc<AppEnvironment>,
}

impl std::fmt::Debug for WaylandState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WaylandState")
            .field("bars", &self.bars.len())
            .field("floating_surfaces", &self.floating_surfaces.len())
            .finish_non_exhaustive()
    }
}

impl WaylandState {
    /// A state with no global bound, no output and no surface yet, sending
    /// display commands to `command_tx`.
    pub(super) fn new(
        hub: Arc<SignalHub>,
        command_tx: tokio::sync::mpsc::Sender<DisplayCommand>,
        app_env: Arc<AppEnvironment>,
    ) -> Self {
        Self {
            bars_rx: hub.bars_rx(),
            hub,
            compositor: None,
            subcompositor: None,
            layer_shell: None,
            xdg_wm_base: None,
            shm: None,
            outputs: OutputList::default(),
            bars: Vec::new(),
            seat: None,
            pointer: PointerDevice::default(),
            keyboard: KeyboardInput::default(),
            command_tx,
            ui_tx: None,
            surface_to_id: HashMap::new(),
            pointer_surface: None,
            pointer_pos: (0.0, 0.0),
            pointer_target: None,
            pointer_grab: PointerGrab::default(),
            floating_surfaces: HashMap::new(),
            pending_children: HashMap::new(),
            last_button_serial: None,
            app_env,
        }
    }

    /// The index of the bar `bar` has on output `output`, if it has one.
    pub(crate) fn bar_position(&self, bar: &BarName, output: &str) -> Option<usize> {
        self.bars
            .iter()
            .position(|candidate| &candidate.bar_name == bar && candidate.output_name == output)
    }

    /// The bar `bar` has on output `output`, if it has one.
    pub(crate) fn bar_on(&self, bar: &BarName, output: &MonitorId) -> Option<&WaylandBar> {
        self.bar_position(bar, output.as_str())
            .and_then(|index| self.bars.get(index))
    }

    /// The edge bar `bar` sits on `output` while that output has its focus: the edge its matching
    /// rules resolve, top while the config has no such bar.
    pub(crate) fn bar_edge(&self, bar: &BarName, output: &MonitorId) -> Edge {
        let focus = self.hub.hyprland_rx().borrow().focus_of(output.as_str());
        let rx = self.hub.config_rx();
        let config = rx.borrow();
        config.bars().get(bar).map_or_else(Edge::default, |found| {
            found.resolve(output.as_str(), focus).bar().edge()
        })
    }

    /// The `[popup]` settings for popups of bar `bar` on `output`: its `[bar.<name>.popup]` and the
    /// popup overrides of the rules that match the output and its focus, over the global `offset`
    /// and `paint`; the global `behavior` stays.
    pub(crate) fn popup_config_for(&self, bar: &BarName, output: &MonitorId) -> PopupConfig {
        let focus = self.hub.hyprland_rx().borrow().focus_of(output.as_str());
        let rx = self.hub.config_rx();
        let config = rx.borrow();
        let global = config.popup();
        config.bars().get(bar).map_or(*global, |found| {
            let resolved = found.resolve(output.as_str(), focus);
            global.overridden_by(resolved.bar().popup())
        })
    }

    /// Whether the bar at `site` lists `trigger` in its `dismiss`, as its matching rules resolve
    /// it while its output has its focus.
    pub(crate) fn dismisses_on(&self, site: &BarSite, trigger: DismissTrigger) -> bool {
        let output = site.output();
        let focus = self.hub.hyprland_rx().borrow().focus_of(output.as_str());
        let rx = self.hub.config_rx();
        let config = rx.borrow();
        config.bars().get(site.bar()).is_some_and(|found| {
            found
                .resolve(output.as_str(), focus)
                .bar()
                .dismiss()
                .contains(&trigger)
        })
    }

    /// Asks the app for a render, without waiting for it to be queued.
    pub(super) fn request_render(&self) {
        let tx = self.command_tx.clone();
        tokio::spawn(async move {
            let _ = tx.send(DisplayCommand::RequestRender).await;
        });
    }

    /// Withdraws the published scale of monitor `output_name`, if it had one.
    pub(super) fn forget_scale(&self, output_name: &str) {
        self.forget_surface_sizes(output_name);
        self.hub
            .monitor_sizes_tx()
            .send_if_modified(|sizes| sizes.remove(&MonitorId::new(output_name)).is_some());
        let mut scales = self.hub.monitor_scales_rx().borrow().clone();
        if scales.remove(&MonitorId::new(output_name)).is_some() {
            let _ = self.hub.monitor_scales_tx().send(scales);
        }
    }

    /// Publishes the size the bar at `index` has now, waking the modules only when it changed.
    pub(super) fn publish_surface_size(&self, index: usize) {
        let Some(bar) = self.bars.get(index) else {
            return;
        };
        let placed = BarSite::new(bar.bar_name.clone(), MonitorId::new(&bar.output_name));
        let configured = *bar.body().size();
        self.hub
            .surface_sizes_tx()
            .send_if_modified(|sizes| sizes.insert(placed, configured) != Some(configured));
    }

    /// Withdraws the published sizes of the surfaces on monitor `output_name`.
    fn forget_surface_sizes(&self, output_name: &str) {
        self.hub.surface_sizes_tx().send_if_modified(|sizes| {
            let published = sizes.len();
            sizes.retain(|site, _| site.output().as_str() != output_name);
            sizes.len() != published
        });
    }

    /// Publishes the logical size of every named output the compositor has said enough about,
    /// waking the modules only when one changed.
    pub(super) fn publish_monitor_sizes(&self) {
        let told = self.outputs.iter().filter(|info| !info.name.is_empty());
        let told = told.filter_map(|info| {
            let size = info.extent.size(info.scale)?;
            Some((MonitorId::new(&info.name), size))
        });
        let told = told.collect::<std::collections::HashMap<_, _>>();
        self.hub.monitor_sizes_tx().send_if_modified(|sizes| {
            let changed = *sizes != told;
            *sizes = told;
            changed
        });
    }

    /// Publishes `scale` as the scale of monitor `output_name`.
    pub(super) fn publish_scale(&self, output_name: &str, scale: i32) {
        let mut scales = self.hub.monitor_scales_rx().borrow().clone();
        let scale_f32 = i16::try_from(scale).map_or(1.0, f32::from);
        scales.insert(MonitorId::new(output_name), Scale::new(scale_f32));
        let _ = self.hub.monitor_scales_tx().send(scales);
    }
}

/// `global`, or the connection failure naming it as not bound.
pub(super) fn bound_global<'a, T>(
    global: Option<&'a T>,
    name: &str,
) -> Result<&'a T, DisplayServerError> {
    global.ok_or_else(|| DisplayServerError::ConnectionFailed {
        reason: format!("{name} not bound"),
    })
}

/// [`allocate_buffer`] for a surface that has nothing to map with yet.
pub(super) fn blank_buffer(
    source: ShmSource<'_>,
    size: Size,
    queue_handle: &QueueHandle<WaylandState>,
) -> Result<ShmBuffer, DisplayServerError> {
    let mut buffer = allocate_buffer(source, size, queue_handle)?;
    buffer.blank();
    Ok(buffer)
}

/// Two `size` slots from `source`, or the internal error allocating them
/// failed with.
pub(super) fn allocate_buffer(
    source: ShmSource<'_>,
    size: Size,
    queue_handle: &QueueHandle<WaylandState>,
) -> Result<ShmBuffer, DisplayServerError> {
    ShmBuffer::new(source, size, queue_handle)
        .map_err(|error| DisplayServerError::Internal(error.to_string()))
}
