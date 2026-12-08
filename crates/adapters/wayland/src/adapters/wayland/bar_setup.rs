//! A bar's layer surface: which outputs get one, how it is opened, and the
//! geometry it reserves on its output.
use super::bar_geometry::{BarGeometry, ExclusiveEdge};
use super::state::{WaylandState, allocate_buffer, bound_global};
use super::types::{ConfigureGate, WaylandBar};
use crate::adapters::shm::ShmSource;
use crate::ports::DisplayServerError;
use cranky_config::domain::{BarConfig, BarLayer, BarLength, BarSize};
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

/// The bar an output is about to get: the output, its name and scale, the
/// layer it is on and its geometry, and the settings it asks for that are not
/// supported yet.
struct BarSpec<'a> {
    output: &'a WlOutput,
    name: String,
    scale: i32,
    layer: Layer,
    geometry: BarGeometry,
    deferred: Vec<&'static str>,
}

/// The globals a bar is opened from.
struct BarGlobals<'a> {
    compositor: &'a WlCompositor,
    layer_shell: &'a ZwlrLayerShellV1,
    shm: ShmSource<'a>,
}

impl WaylandState {
    pub(crate) fn create_bar(
        &mut self,
        output: &WlOutput,
        queue_handle: &QueueHandle<Self>,
    ) -> Result<(), DisplayServerError> {
        let Some(spec) = self.bar_spec(output)? else {
            return Ok(());
        };
        log_creating(&spec);
        let bar = self.bar_globals()?.open_bar(&spec, queue_handle)?;
        log_caveats(&spec);
        self.bars.push(bar);
        self.publish_scale(&spec.name, spec.scale);
        Ok(())
    }

    /// Every named output without a bar.
    pub(super) fn outputs_without_bars(&self) -> Vec<WlOutput> {
        self.outputs
            .iter()
            .filter(|info| !info.name.is_empty())
            .filter(|info| !self.bars.iter().any(|bar| bar.output_name == info.name))
            .map(|info| info.output.clone())
            .collect()
    }

    /// The bar `output` should get, or `None` while it has no name or once
    /// it has a bar.
    fn bar_spec<'a>(
        &self,
        output: &'a WlOutput,
    ) -> Result<Option<BarSpec<'a>>, DisplayServerError> {
        let info = self
            .outputs
            .iter()
            .find(|info| &info.output == output)
            .ok_or_else(|| DisplayServerError::ConnectionFailed {
                reason: "Output not found".to_string(),
            })?;
        if info.name.is_empty() || self.bars.iter().any(|bar| bar.output_name == info.name) {
            return Ok(None);
        }
        let config = self.hub.config_rx().borrow().clone();
        let bar = config.bars().running();
        let version = self.layer_shell.as_ref().map_or(0, Proxy::version);
        Ok(Some(BarSpec {
            output,
            name: info.name.clone(),
            scale: info.scale,
            layer: layer_of(bar),
            geometry: BarGeometry::from_bar(bar, config.root(), version),
            deferred: deferred_keys(bar),
        }))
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

impl BarGlobals<'_> {
    /// Opens `spec`'s bar, not configured yet.
    fn open_bar(
        &self,
        spec: &BarSpec<'_>,
        queue_handle: &QueueHandle<WaylandState>,
    ) -> Result<WaylandBar, DisplayServerError> {
        let (surface, layer_surface) = self.open_layer_surface(spec, queue_handle);
        let size = spec.geometry.initial_size();
        let shm_buffer = allocate_buffer(self.shm, size, queue_handle)?;
        Ok(WaylandBar {
            output_name: spec.name.clone(),
            surface,
            layer_surface,
            shm_buffer,
            width: size.width(),
            height: size.height(),
            geometry: spec.geometry,
            scale: spec.scale,
            module_surfaces: HashMap::new(),
            configure: ConfigureGate::Pending,
        })
    }

    /// A surface at `spec`'s scale with a layer surface on `spec`'s layer,
    /// placed and sized as its geometry says, and committed.
    fn open_layer_surface(
        &self,
        spec: &BarSpec<'_>,
        queue_handle: &QueueHandle<WaylandState>,
    ) -> (WlSurface, ZwlrLayerSurfaceV1) {
        let surface = self.compositor.create_surface(queue_handle, ());
        surface.set_buffer_scale(spec.scale);
        let layer_surface = self.layer_shell.get_layer_surface(
            &surface,
            Some(spec.output),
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

/// The layer-shell layer `bar` is drawn on.
const fn layer_of(bar: &BarConfig) -> Layer {
    match bar.layer() {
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
fn log_creating(spec: &BarSpec<'_>) {
    debug!(
        "Creating bar for output: {} (scale: {}, geometry: {:?})",
        spec.name, spec.scale, spec.geometry
    );
}

/// Warns about what `spec`'s bar asks for and cannot have yet: settings that
/// fall back until #228, and an exclusive zone a layer shell older than
/// version 5 cannot place.
fn log_caveats(spec: &BarSpec<'_>) {
    for key in &spec.deferred {
        log_deferred_key(&spec.name, key);
    }
    if spec.geometry.exclusive_edge() == ExclusiveEdge::Unsupported {
        log_unreserved_zone(spec);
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
fn log_unreserved_zone(spec: &BarSpec<'_>) {
    warn!(
        "bar on {} reserves no space: aligning to a corner needs zwlr_layer_shell_v1 version 5, found {}",
        spec.name,
        spec.geometry.shell_version()
    );
}
