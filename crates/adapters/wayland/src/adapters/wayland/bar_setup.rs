//! A bar's layer surface: which outputs get one, how it is opened, and the
//! geometry it reserves on its output.
use super::bar_geometry::{BarGeometry, ExclusiveEdge};
use super::focus::monitor_focus;
use super::state::{WaylandState, allocate_buffer, bound_global};
use super::types::{ConfigureGate, Resume, WaylandBar, WaylandOutputInfo};
use crate::adapters::shm::ShmSource;
use crate::ports::DisplayServerError;
use cranky_config::domain::{BarConfig, BarLayer, BarLength, BarSize, Visibility, accepts_output};
use std::collections::HashMap;
use tracing::{debug, warn};
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_output::WlOutput, wl_surface::WlSurface,
};
use wayland_client::{Proxy, QueueHandle};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
};

/// The bar an output is about to get: the bar and the output, its name and scale, the layer it is
/// on and its geometry, and the settings it asks for that are not supported yet.
struct BarSpec {
    bar: BarConfig,
    output: WlOutput,
    name: String,
    scale: i32,
    layer: Layer,
    geometry: BarGeometry,
    visibility: Visibility,
    deferred: Vec<&'static str>,
}

/// The globals a bar is opened from.
struct BarGlobals<'a> {
    compositor: &'a WlCompositor,
    layer_shell: &'a ZwlrLayerShellV1,
    shm: ShmSource<'a>,
}

impl WaylandState {
    /// Opens every bar an output accepts and has not got yet, outputs in turn, each output's bars
    /// by ascending `order` then name, so the compositor reserves their zones in that order.
    pub(crate) fn create_bars(
        &mut self,
        queue_handle: &QueueHandle<Self>,
    ) -> Result<(), DisplayServerError> {
        for spec in self.missing_bars() {
            log_creating(&spec);
            let opened = self.bar_globals()?.open_bar(&spec, queue_handle)?;
            log_caveats(&spec);
            self.bars.push(opened);
            self.publish_scale(&spec.name, spec.scale);
        }
        Ok(())
    }

    /// The bars that outputs accept and have not got, in the order they are opened.
    fn missing_bars(&self) -> Vec<BarSpec> {
        let config = self.hub.config_rx().borrow().clone();
        let named = self.outputs.iter().filter(|info| !info.name.is_empty());
        named
            .flat_map(|info| {
                let bars = config.bars().in_creation_order();
                let focus = monitor_focus(&self.hub, &info.name);
                bars.into_iter()
                    .filter(|bar| self.is_missing(bar, info))
                    .map(|bar| bar.resolve(&info.name, focus))
                    .map(|resolved| self.spec_for(resolved.bar(), info))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The surface `bar` gets on `info`'s output, starting in the state the bar states ask for.
    fn spec_for(&self, bar: &BarConfig, info: &WaylandOutputInfo) -> BarSpec {
        let version = self.layer_shell.as_ref().map_or(0, Proxy::version);
        let mut spec = BarSpec::new(bar, info, version);
        spec.visibility = self.desired_visibility(bar, &info.name);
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
            shm: ShmSource::new(
                bound_global(self.shm.as_ref(), "SHM")?,
                self.app_env.xdg_runtime_dir().as_path(),
            ),
        })
    }
}

impl BarSpec {
    /// The surface `bar` gets on `info`'s output, on a layer shell of `shell_version`.
    fn new(bar: &BarConfig, info: &WaylandOutputInfo, shell_version: u32) -> Self {
        Self {
            bar: bar.clone(),
            output: info.output.clone(),
            name: info.name.clone(),
            scale: info.scale,
            layer: layer_of(bar.layer()),
            geometry: BarGeometry::from_bar(bar, shell_version),
            visibility: bar.visible(),
            deferred: deferred_keys(bar),
        }
    }
}

impl BarGlobals<'_> {
    /// Opens `spec`'s bar, not configured yet.
    fn open_bar(
        &self,
        spec: &BarSpec,
        queue_handle: &QueueHandle<WaylandState>,
    ) -> Result<WaylandBar, DisplayServerError> {
        let (surface, layer_surface) = self.open_layer_surface(spec, queue_handle);
        let size = spec.geometry.initial_size();
        let shm_buffer = allocate_buffer(self.shm, size, queue_handle)?;
        Ok(WaylandBar {
            bar_name: spec.bar.name().clone(),
            output_name: spec.name.clone(),
            surface,
            layer_surface,
            shm_buffer,
            width: size.width(),
            height: size.height(),
            geometry: spec.geometry,
            layer: spec.bar.layer(),
            skipped_rules: Vec::new(),
            scale: spec.scale,
            module_surfaces: HashMap::new(),
            configure: ConfigureGate::Pending,
            visibility: spec.visibility,
            held: HashMap::new(),
            resume: Resume::Nothing,
            slide: None,
        })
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

/// The layer-shell layer a bar on `layer` is drawn on.
pub(super) const fn layer_of(layer: BarLayer) -> Layer {
    match layer {
        BarLayer::Background => Layer::Background,
        BarLayer::Bottom => Layer::Bottom,
        BarLayer::Top => Layer::Top,
        BarLayer::Overlay => Layer::Overlay,
    }
}

/// The settings of `bar` that ask for what #228 adds and that fall back until then.
fn deferred_keys(bar: &BarConfig) -> Vec<&'static str> {
    let mut keys = Vec::new();
    if bar.size() == BarSize::Auto {
        keys.push("size = \"auto\" (drawn 30 pixels thick)");
    }
    if matches!(bar.length(), BarLength::Percent(_)) {
        keys.push("a percentage length (drawn as \"fill\")");
    }
    keys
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

/// Warns about what `spec`'s bar asks for and cannot have yet: settings that
/// fall back until #228, and an exclusive zone a layer shell older than
/// version 5 cannot place.
fn log_caveats(spec: &BarSpec) {
    for key in &spec.deferred {
        log_deferred_key(&spec.name, key);
    }
    if spec.geometry.exclusive_edge() == ExclusiveEdge::Unsupported {
        log_unreserved_zone(spec);
    }
    if BarGeometry::keyboard_fell_back(&spec.bar, spec.geometry.shell_version()) {
        log_keyboard_fallback(spec);
    }
}

/// Logs that the bar on `output` asks for `key`, which falls back until #228.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_deferred_key(output: &str, key: &str) {
    warn!("bar on {output} uses {key}: not supported until #228");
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
