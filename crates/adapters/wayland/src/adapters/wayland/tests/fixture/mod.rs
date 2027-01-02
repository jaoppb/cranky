//! A compositor-less `WaylandState` for unit tests: protocol objects are
//! bound over a socket pair nobody reads from, so requests are just queued.

mod backdrop;
mod bar;
mod output;
pub mod pointer;
pub(in crate::adapters::wayland::tests) mod positioner;
pub mod request;
mod seat;
pub mod state;
pub use request::show_request;
pub use state::{environment_with_runtime_dir, lose_runtime_dir};
mod subsurface;
pub mod wire;

use crate::adapters::shm::{ShmBuffer, ShmSource};
use crate::adapters::wayland::bar_canvas::BarCanvas;
use crate::adapters::wayland::bar_fade::BarFade;
use crate::adapters::wayland::bar_geometry::BarGeometry;
use crate::adapters::wayland::bar_resize::ResizeState;
use crate::adapters::wayland::bar_wait::Unconfirmed;
use crate::adapters::wayland::children::Children;
use crate::adapters::wayland::input_region::BarInput;
use crate::adapters::wayland::state::WaylandState;
use crate::adapters::wayland::types::{ConfigureGate, FloatingSurface, Resume, WaylandBar};
use cranky_config::domain::{BarConfig, BarLayer, BarSize, InputMode, Paint, Visibility};
use cranky_primitives::geometry::Size;
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{BarName, ModuleId, MonitorId};
use cranky_render::layout_engine::domain::{FloatingKind, PopupTarget};
use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::path::Path;
use wayland_client::backend::Backend;
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_shm::WlShm, wl_subcompositor::WlSubcompositor,
    wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols::wp::alpha_modifier::v1::client::wp_alpha_modifier_v1::WpAlphaModifierV1;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use wayland_protocols::xdg::shell::client::xdg_surface::{Event as XdgSurfaceEvent, XdgSurface};
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{
    Layer, ZwlrLayerShellV1,
};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;

pub(crate) struct Fake {
    server: UnixStream,
    connection: Connection,
    _queue: EventQueue<WaylandState>,
    pub(crate) queue_handle: QueueHandle<WaylandState>,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    shm: WlShm,
    xdg_wm_base: XdgWmBase,
    layer_shell: ZwlrLayerShellV1,
    viewporter: WpViewporter,
    alpha_modifier: WpAlphaModifierV1,
}

impl Fake {
    pub(crate) fn new() -> Self {
        Self::with_layer_shell_version(5)
    }

    /// A fixture whose compositor announces `zwlr_layer_shell_v1` at `version`.
    pub(crate) fn with_layer_shell_version(version: u32) -> Self {
        let (client, server) = UnixStream::pair().expect("socket pair");
        let connection = Connection::from_backend(Backend::connect(client).expect("backend"));
        let queue = connection.new_event_queue::<WaylandState>();
        let queue_handle = queue.handle();
        let registry = connection.display().get_registry(&queue_handle, ());
        // Versions high enough for set_buffer_scale/damage_buffer/reposition.
        let compositor = registry.bind(1, 4, &queue_handle, ());
        let subcompositor = registry.bind(2, 1, &queue_handle, ());
        let shm = registry.bind(3, 1, &queue_handle, ());
        let xdg_wm_base = registry.bind(4, 3, &queue_handle, ());
        let layer_shell = registry.bind(5, version, &queue_handle, ());
        let viewporter = registry.bind(6, 1, &queue_handle, ());
        let alpha_modifier = registry.bind(7, 1, &queue_handle, ());
        Self {
            server,
            connection,
            _queue: queue,
            queue_handle,
            compositor,
            subcompositor,
            shm,
            xdg_wm_base,
            layer_shell,
            viewporter,
            alpha_modifier,
        }
    }

    /// The wire id of the `wp_alpha_modifier_v1` global, the target of `get_surface`.
    pub(crate) fn alpha_modifier_id(&self) -> u32 {
        wire::id(&self.alpha_modifier)
    }

    /// The wire id of the subcompositor, the target of `get_subsurface`.
    pub(crate) fn subcompositor_id(&self) -> u32 {
        wire::id(&self.subcompositor)
    }

    /// An empty canvas of the form `paint` names, taking the pointer everywhere.
    fn canvas(&self, paint: Paint) -> BarCanvas {
        let compositor = self.compositor.clone();
        let input = BarInput::new(InputMode::Surface, compositor, self.queue_handle.clone());
        BarCanvas::new(paint, input)
    }

    /// A configured bar on `name` at `scale` that paints its modules into one buffer.
    pub(crate) fn composite_bar(&self, name: &str, scale: i32) -> WaylandBar {
        let mut bar = self.bar(name, scale);
        bar.canvas = self.canvas(Paint::Composite);
        bar
    }

    /// The wire id of the layer-shell global, the target of `get_layer_surface`.
    pub(crate) fn layer_shell_id(&self) -> u32 {
        wire::id(&self.layer_shell)
    }

    pub(crate) fn shm_buffer(&self, size: Size) -> ShmBuffer {
        ShmBuffer::new(
            ShmSource::new(&self.shm, Path::new("/tmp")),
            size,
            &self.queue_handle,
        )
        .expect("shm buffer")
    }

    /// Binds the global `name` at `version` as whatever interface the caller names.
    pub(crate) fn global<I>(&self, name: u32, version: u32) -> I
    where
        I: wayland_client::Proxy + 'static,
        WaylandState: Dispatch<I, ()>,
    {
        let registry = self
            .connection
            .display()
            .get_registry(&self.queue_handle, ());
        registry.bind(name, version, &self.queue_handle, ())
    }

    /// A bare `wl_surface`, standing in for a bar module's subsurface.
    pub(crate) fn surface(&self) -> WlSurface {
        self.compositor.create_surface(&self.queue_handle, ())
    }

    pub(crate) fn xdg_surface(&self) -> XdgSurface {
        let surface = self.compositor.create_surface(&self.queue_handle, ());
        self.xdg_wm_base
            .get_xdg_surface(&surface, &self.queue_handle, ())
    }

    /// A shown, not yet configured floating surface of `size` whose owner
    /// frame is `base`.
    pub(crate) fn floating(&self, size: Size, base: RenderBuffer) -> FloatingSurface {
        self.floating_with((size, base), Paint::Composite)
    }

    /// [`Fake::floating`] holding its children in the form `embed` names.
    pub(crate) fn floating_with(
        &self,
        (size, base): (Size, RenderBuffer),
        embed: Paint,
    ) -> FloatingSurface {
        let surface = self.compositor.create_surface(&self.queue_handle, ());
        let xdg_surface = self
            .xdg_wm_base
            .get_xdg_surface(&surface, &self.queue_handle, ());
        let positioner = self.xdg_wm_base.create_positioner(&self.queue_handle, ());
        let xdg_popup = xdg_surface.get_popup(None, &positioner, &self.queue_handle, ());
        FloatingSurface {
            surface,
            xdg_surface,
            xdg_popup,
            shm_buffer: self.shm_buffer(size),
            size,
            reposition_token: 0,
            children: Children::new(embed),
            parent: None,
            base,
            configure: ConfigureGate::default(),
            scale: 1,
        }
    }

    /// Delivers the first `xdg_surface.configure` for `kind` through the real
    /// dispatch handler.
    pub(crate) fn configure(&self, state: &mut WaylandState, kind: &FloatingKind) {
        let xdg_surface = state
            .floating_surfaces
            .get(kind)
            .map(|floating| floating.xdg_surface.clone())
            .expect("floating surface");
        <WaylandState as Dispatch<XdgSurface, ()>>::event(
            state,
            &xdg_surface,
            XdgSurfaceEvent::Configure { serial: 1 },
            &(),
            &self.connection,
            &self.queue_handle,
        );
    }

    /// A configured bar on output `name` with buffer scale `scale`.
    /// The geometry of a bar one pixel thick, which no test config asks for.
    pub(in crate::adapters::wayland) fn bar_geometry() -> BarGeometry {
        BarGeometry::from_bar(&BarConfig::default().with_size(BarSize::Pixels(1)), 5)
    }

    pub(crate) fn bar(&self, name: &str, scale: i32) -> WaylandBar {
        self.bar_of((BarName::main(), name), scale)
    }

    /// A configured bar on `(bar, output)` with buffer scale `scale`.
    pub(crate) fn bar_of(&self, (bar, name): (BarName, &str), scale: i32) -> WaylandBar {
        let surface = self.compositor.create_surface(&self.queue_handle, ());
        let layer_surface = self.layer_surface_of(&surface);
        WaylandBar {
            bar_name: bar,
            output_name: name.to_string(),
            surface,
            layer_surface,
            shm_buffer: self.shm_buffer(Size::new(1, 1)),
            width: 1,
            height: 1,
            geometry: Self::bar_geometry(),
            layer: BarLayer::Top,
            skipped_rules: Vec::new(),
            scale,
            canvas: self.canvas(Paint::Subsurface),
            configure: ConfigureGate::Configured,
            visibility: Visibility::Shown,
            held: HashMap::new(),
            resume: Resume::Nothing,
            slide: None,
            resize: ResizeState::default(),
            unconfirmed: Unconfirmed::default(),
            backdrop: None,
            fade: BarFade::default(),
        }
    }

    /// A layer surface on the top layer for `surface`, on no particular output.
    fn layer_surface_of(&self, surface: &WlSurface) -> ZwlrLayerSurfaceV1 {
        let namespace = "cranky".to_string();
        let layer = Layer::Top;
        let shell = &self.layer_shell;
        shell.get_layer_surface(surface, None, layer, namespace, &self.queue_handle, ())
    }
}

pub(crate) fn popup_kind() -> FloatingKind {
    FloatingKind::Popup(PopupTarget::new(ModuleId::new(1), MonitorId::new("DP-1")))
}

/// A `width`×`height` buffer filled with one premultiplied ARGB pixel.
pub(crate) fn solid(width: u32, height: u32, px: [u8; 4]) -> RenderBuffer {
    let count = usize::try_from(width.saturating_mul(height)).unwrap_or(0);
    RenderBuffer::new(px.repeat(count), Size::new(width, height))
}

/// Bytes of the slot `commit_surface` just attached (it swaps afterwards).
pub(crate) fn committed_bytes(shm: &mut ShmBuffer) -> Vec<u8> {
    shm.swap_buffers();
    let bytes = shm.mmap_mut().to_vec();
    shm.swap_buffers();
    bytes
}
