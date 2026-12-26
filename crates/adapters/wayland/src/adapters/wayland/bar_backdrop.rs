//! The transparent surface under a bar that takes the pointer press outside it: one per bar and
//! output, as large as the output, mapped while the bar is shown and unmapped the moment a hide
//! starts, before any slide, so an animation neither moves nor delays it.
//!
//! Every backdrop of an output is created before any bar's layer surface and is on `top` for a bar
//! on `top` or `overlay`, so the compositor stacks it under every bar there (`backdrop_layer`): a
//! press on another cranky bar lands on that bar, and only a press that reaches no bar of ours
//! reaches the backdrop.
//!
//! Seams for what builds on it: `bar_dismiss::dismiss_bar` decides what a press on it does, and
//! `show_bar` / `hide_bar` are the only places that map and unmap it.

use super::floating_anchor::to_i32;
use super::state::{WaylandState, allocate_buffer};
use super::types::WaylandBar;
use super::unmap_barrier::LayerContent;
use crate::adapters::shm::{ShmBuffer, ShmSource};
use crate::ports::DisplayServerError;
use cranky_config::domain::DismissTrigger;
use cranky_events::signals::BarSite;
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::Size;
use tracing::warn;
use wayland_client::QueueHandle;
use wayland_client::protocol::{
    wl_compositor::WlCompositor, wl_output::WlOutput, wl_surface::WlSurface,
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

/// Whether a bar's backdrop is ever mapped: the bar, or a rule of it, lists `click_outside` in
/// `dismiss`. Every bar gets a backdrop to keep it under the bars, so this only says whether a
/// missing one is worth a warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BackdropNeed {
    /// Nothing ever dismisses the bar by a press outside it; its backdrop stays unmapped.
    None,
    /// The bar or one of its rules lists `click_outside`.
    Wanted,
}

/// The layer the backdrop of a bar on `bar_layer` is on: `top` for a bar on `top` or `overlay`, so
/// it sits under the bars of both, and the bar's own layer for `bottom` and `background`, which it
/// then covers like any surface above them.
pub(super) const fn backdrop_layer(bar_layer: Layer) -> Layer {
    match bar_layer {
        Layer::Top | Layer::Overlay => Layer::Top,
        other => other,
    }
}

/// What a backdrop is opened from.
pub(super) struct BackdropSource<'a> {
    pub(super) compositor: &'a WlCompositor,
    pub(super) layer_shell: &'a ZwlrLayerShellV1,
    pub(super) viewporter: &'a WpViewporter,
    pub(super) shm: ShmSource<'a>,
}

/// Where a backdrop goes: the output of its bar and the layer the bar is on.
pub(super) struct BackdropPlace<'a> {
    pub(super) output: Option<&'a WlOutput>,
    pub(super) layer: Layer,
}

/// How far a backdrop is from being on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mapping {
    /// No buffer attached: the compositor shows nothing.
    Unmapped,
    /// Asked for a configure, which attaches the buffer.
    Requested,
    /// The buffer is attached.
    Mapped,
}

/// The surface under a bar that takes the pointer press outside it.
pub(super) struct Backdrop {
    surface: WlSurface,
    layer_surface: ZwlrLayerSurfaceV1,
    viewport: WpViewport,
    /// A 1x1 transparent frame, stretched to the output by `viewport`.
    buffer: ShmBuffer,
    mapping: Mapping,
    pub(super) content: LayerContent,
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        self.viewport.destroy();
        self.layer_surface.destroy();
        self.surface.destroy();
    }
}

impl Backdrop {
    /// A backdrop for `place`, with its role and nothing committed: until it is mapped it has
    /// sent the compositor nothing else.
    ///
    /// # Errors
    ///
    /// The shared memory for its transparent pixel could not be allocated.
    pub(super) fn open(
        source: &BackdropSource<'_>,
        place: &BackdropPlace<'_>,
        queue_handle: &QueueHandle<WaylandState>,
    ) -> Result<Self, DisplayServerError> {
        let mut buffer = allocate_buffer(source.shm, Size::new(1, 1), queue_handle)?;
        buffer.mmap_mut().fill(0);
        let surface = source.compositor.create_surface(queue_handle, ());
        let layer_surface = source.layer_shell.get_layer_surface(
            &surface,
            place.output,
            place.layer,
            "cranky-backdrop".to_string(),
            queue_handle,
            (),
        );
        layer_surface.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        layer_surface.set_size(0, 0);
        layer_surface.set_exclusive_zone(-1);
        layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
        let viewport = source.viewporter.get_viewport(&surface, queue_handle, ());
        Ok(Self {
            surface,
            layer_surface,
            viewport,
            buffer,
            mapping: Mapping::Unmapped,
            content: LayerContent::default(),
        })
    }

    /// Maps the backdrop: at once on a configure its surface holds, else by the commit that asks
    /// the compositor for one, which puts the buffer on it.
    pub(super) fn request_map(&mut self) {
        self.mapping = Mapping::Requested;
        if self.content.holds_configure() {
            self.attach_pixel();
        }
        self.surface.commit();
    }

    /// Answers the configure to `size`: the first one after a map request attaches the transparent
    /// pixel, a later one (the output resized) only stretches it again. An unmapped backdrop
    /// only keeps the size, for the map that uses this configure.
    pub(super) fn on_configure(&mut self, size: Size) {
        self.stretch_to(size);
        if self.mapping == Mapping::Unmapped {
            return;
        }
        if self.mapping == Mapping::Requested {
            self.attach_pixel();
        }
        self.surface.commit();
    }

    /// Attaches the transparent pixel; the commit is the caller's.
    fn attach_pixel(&mut self) {
        self.surface.set_buffer_scale(1);
        self.surface
            .attach(Some(self.buffer.current_buffer()), 0, 0);
        self.surface.damage_buffer(0, 0, 1, 1);
        self.mapping = Mapping::Mapped;
        self.content.attached();
    }

    /// Stretches the pixel over `size`, unless the compositor left an axis to the client.
    fn stretch_to(&self, size: Size) {
        if size.width() == 0 || size.height() == 0 {
            return;
        }
        self.viewport
            .set_destination(to_i32(size.width()), to_i32(size.height()));
    }

    /// Takes the backdrop off the screen, if it is on it or about to be.
    pub(super) fn unmap(&mut self) {
        if self.mapping == Mapping::Unmapped {
            return;
        }
        self.mapping = Mapping::Unmapped;
        self.surface.attach(None, 0, 0);
        self.surface.commit();
        self.content.unmapped();
    }

    /// Moves the backdrop to `layer`, with its bar.
    pub(super) fn move_to_layer(&self, layer: Layer) {
        self.layer_surface.set_layer(layer);
        if self.mapping == Mapping::Mapped {
            self.surface.commit();
        }
    }

    /// The backdrop's own surface, which tests put the pointer on.
    #[cfg(test)]
    pub(super) const fn surface(&self) -> &WlSurface {
        &self.surface
    }

    /// The backdrop's own layer surface, which tests find on the wire.
    #[cfg(test)]
    pub(super) const fn layer_surface(&self) -> &ZwlrLayerSurfaceV1 {
        &self.layer_surface
    }

    /// Whether the backdrop is on the screen or has been asked to be, which tests read.
    #[cfg(test)]
    pub(super) fn is_mapped(&self) -> bool {
        self.mapping != Mapping::Unmapped
    }

    /// Whether `surface` is the backdrop's.
    pub(super) fn owns(&self, surface: &WlSurface) -> bool {
        &self.surface == surface
    }

    /// Whether `layer_surface` is the backdrop's.
    pub(super) fn is_layer_surface(&self, layer_surface: &ZwlrLayerSurfaceV1) -> bool {
        &self.layer_surface == layer_surface
    }
}

impl WaylandBar {
    /// Moves the bar's backdrop, if it has one, to the layer a bar on `bar_layer` gets.
    pub(super) fn move_backdrop_to(&self, bar_layer: Layer) {
        if let Some(backdrop) = &self.backdrop {
            backdrop.move_to_layer(backdrop_layer(bar_layer));
        }
    }
}

impl WaylandState {
    /// The index of the bar whose backdrop `surface` is.
    pub(super) fn backdrop_bar(&self, surface: &WlSurface) -> Option<usize> {
        self.bars.iter().position(|bar| {
            bar.backdrop
                .as_ref()
                .is_some_and(|backdrop| backdrop.owns(surface))
        })
    }

    /// Maps the backdrop of the bar at `index` when the bar lists `click_outside` as it resolves
    /// on its output now.
    pub(super) fn map_backdrop(&mut self, index: usize) {
        let Some(bar) = self.bars.get(index) else {
            return;
        };
        let site = BarSite::new(bar.bar_name.clone(), MonitorId::new(&bar.output_name));
        if !self.dismisses_on(&site, DismissTrigger::ClickOutside) {
            return;
        }
        if let Some(backdrop) = self
            .bars
            .get_mut(index)
            .and_then(|bar| bar.backdrop.as_mut())
        {
            backdrop.request_map();
        }
    }

    /// Takes the backdrop of the bar at `index` off the screen.
    pub(super) fn unmap_backdrop(&mut self, index: usize) {
        if let Some(backdrop) = self
            .bars
            .get_mut(index)
            .and_then(|bar| bar.backdrop.as_mut())
        {
            backdrop.unmap();
        }
    }
}

/// Answers a layer-surface configure when it is a backdrop's; whether it was.
pub(super) fn on_backdrop_configure(
    state: &mut WaylandState,
    layer_surface: &ZwlrLayerSurfaceV1,
    size: Size,
) -> bool {
    let backdrop = state
        .bars
        .iter_mut()
        .filter_map(|bar| bar.backdrop.as_mut())
        .find(|backdrop| backdrop.is_layer_surface(layer_surface));
    let Some(backdrop) = backdrop else {
        return false;
    };
    backdrop.on_configure(size);
    true
}

/// Logs that the backdrop of a bar on `output` could not be opened, so a press outside the bar
/// will not hide it.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
pub(super) fn log_backdrop_failed(output: &str, error: &DisplayServerError) {
    warn!(
        "bar on {output} lists \"click_outside\" in dismiss, but its backdrop failed to open: {error}"
    );
}

/// Logs that a bar on `output` lists `click_outside` in `dismiss` and the compositor has no
/// `wp_viewporter`, which the backdrop needs.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
pub(super) fn log_no_viewporter(output: &str) {
    warn!(
        "bar on {output} lists \"click_outside\" in dismiss, which needs wp_viewporter: a click outside will not hide it"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::wayland::tests::fixture::Fake;
    use crate::adapters::wayland::tests::fixture::wire::{Request, id};
    use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::Event;

    /// `wl_surface.{destroy,attach,commit}`, `wp_viewport.set_destination` and
    /// `zwlr_layer_surface_v1.{set_size,set_anchor,set_exclusive_zone,set_keyboard_interactivity,
    /// ack_configure,destroy,set_layer}`.
    const DESTROY: u16 = 0;
    const ATTACH: u16 = 1;
    const COMMIT: u16 = 6;
    const SET_DESTINATION: u16 = 2;
    const SET_SIZE: u16 = 0;
    const SET_ANCHOR: u16 = 1;
    const SET_EXCLUSIVE_ZONE: u16 = 2;
    const SET_KEYBOARD_INTERACTIVITY: u16 = 4;
    const ACK_CONFIGURE: u16 = 6;
    const LAYER_SURFACE_DESTROY: u16 = 7;
    const SET_LAYER: u16 = 8;
    const ALL_EDGES: u32 = 15;

    fn sent_to(requests: &[Request], object: u32) -> Vec<(u16, [u32; 4])> {
        requests
            .iter()
            .filter(|request| request.object == object)
            .map(|request| (request.opcode, request.args))
            .collect()
    }

    /// Delivers the compositor's configure to `size` through the real dispatch.
    fn configure(fake: &Fake, state: &mut WaylandState, size: (u32, u32)) {
        let layer_surface = state.bars[0]
            .backdrop
            .as_ref()
            .unwrap()
            .layer_surface
            .clone();
        let event = Event::Configure {
            serial: 7,
            width: size.0,
            height: size.1,
        };
        fake.deliver(state, (&layer_surface, event));
    }

    fn state_with_backdrop(fake: &Fake) -> WaylandState {
        let mut state = fake.state(cranky_config::domain::Paint::Composite);
        state.bars.push(fake.bar("DP-1", 1));
        state.bars[0].backdrop = Some(fake.backdrop());
        state
    }

    fn backdrop_of(state: &WaylandState) -> &Backdrop {
        state.bars[0].backdrop.as_ref().unwrap()
    }

    #[test]
    fn opening_a_backdrop_sends_its_role_and_commits_nothing() {
        let fake = Fake::new();
        fake.requests();
        let backdrop = fake.backdrop();

        let requests = fake.requests();
        assert_eq!(
            sent_to(&requests, id(&backdrop.layer_surface)),
            [
                (SET_ANCHOR, [ALL_EDGES, 0, 0, 0]),
                (SET_SIZE, [0, 0, 0, 0]),
                (SET_EXCLUSIVE_ZONE, [u32::MAX, 0, 0, 0]),
                (SET_KEYBOARD_INTERACTIVITY, [0, 0, 0, 0]),
            ]
        );
        assert_eq!(sent_to(&requests, id(&backdrop.surface)), []);
    }

    /// The state of a bar whose backdrop was asked to map and not yet configured, and the wire
    /// ids of the backdrop's `(surface, viewport, layer surface)`.
    fn requested_map(fake: &Fake) -> (WaylandState, (u32, u32, u32)) {
        let mut state = state_with_backdrop(fake);
        let backdrop = backdrop_of(&state);
        let ids = (
            id(&backdrop.surface),
            id(&backdrop.viewport),
            id(&backdrop.layer_surface),
        );
        state.bars[0].backdrop.as_mut().unwrap().request_map();
        (state, ids)
    }

    fn opcodes(requests: &[Request], object: u32) -> Vec<u16> {
        sent_to(requests, object)
            .iter()
            .map(|(opcode, _)| *opcode)
            .collect()
    }

    #[test]
    fn a_map_request_commits_an_empty_surface_to_ask_for_a_configure() {
        let fake = Fake::new();
        let mut state = state_with_backdrop(&fake);
        let surface = id(&backdrop_of(&state).surface);
        fake.requests();

        state.bars[0].backdrop.as_mut().unwrap().request_map();

        assert_eq!(sent_to(&fake.requests(), surface), [(COMMIT, [0; 4])]);
    }

    #[test]
    fn the_configure_after_a_map_request_stretches_and_attaches_the_pixel() {
        let fake = Fake::new();
        let (mut state, (surface, viewport, layer_surface)) = requested_map(&fake);
        fake.requests();

        configure(&fake, &mut state, (1280, 720));

        let requests = fake.requests();
        assert_eq!(
            sent_to(&requests, layer_surface),
            [(ACK_CONFIGURE, [7, 0, 0, 0])]
        );
        assert_eq!(
            sent_to(&requests, viewport),
            [(SET_DESTINATION, [1280, 720, 0, 0])]
        );
        let opcodes = opcodes(&requests, surface);
        assert!(opcodes.contains(&ATTACH));
        assert_eq!(opcodes.last(), Some(&COMMIT));
    }

    #[test]
    fn a_configure_while_mapped_only_stretches_again() {
        let fake = Fake::new();
        let (mut state, (surface, viewport, _)) = requested_map(&fake);
        configure(&fake, &mut state, (1280, 720));
        fake.requests();

        configure(&fake, &mut state, (1920, 1080));

        let requests = fake.requests();
        assert_eq!(opcodes(&requests, surface), [COMMIT]);
        assert_eq!(
            sent_to(&requests, viewport),
            [(SET_DESTINATION, [1920, 1080, 0, 0])]
        );
    }

    #[test]
    fn a_configure_of_an_unmapped_backdrop_is_acknowledged_and_puts_nothing_on_it() {
        let fake = Fake::new();
        let mut state = state_with_backdrop(&fake);
        let (surface, layer_surface) = (
            id(&backdrop_of(&state).surface),
            id(&backdrop_of(&state).layer_surface),
        );
        fake.requests();

        configure(&fake, &mut state, (1280, 720));

        let requests = fake.requests();
        assert_eq!(sent_to(&requests, surface), []);
        assert_eq!(
            sent_to(&requests, layer_surface),
            [(ACK_CONFIGURE, [7, 0, 0, 0])]
        );
    }

    #[test]
    fn unmapping_attaches_nothing_once() {
        let fake = Fake::new();
        let mut state = state_with_backdrop(&fake);
        state.bars[0].backdrop.as_mut().unwrap().request_map();
        configure(&fake, &mut state, (1280, 720));
        let surface = id(&backdrop_of(&state).surface);
        fake.requests();

        state.unmap_backdrop(0);
        state.unmap_backdrop(0);

        assert_eq!(
            sent_to(&fake.requests(), surface),
            [(ATTACH, [0; 4]), (COMMIT, [0; 4])]
        );
    }

    #[test]
    fn moving_the_bar_to_a_layer_moves_the_backdrop_first_and_commits_only_while_mapped() {
        let fake = Fake::new();
        let mut state = state_with_backdrop(&fake);
        let (surface, layer_surface) = (
            id(&backdrop_of(&state).surface),
            id(&backdrop_of(&state).layer_surface),
        );
        fake.requests();

        backdrop_of(&state).move_to_layer(Layer::Overlay);
        let requests = fake.requests();
        assert_eq!(
            sent_to(&requests, layer_surface),
            [(SET_LAYER, [3, 0, 0, 0])]
        );
        assert_eq!(sent_to(&requests, surface), []);

        state.bars[0].backdrop.as_mut().unwrap().request_map();
        configure(&fake, &mut state, (1280, 720));
        fake.requests();
        backdrop_of(&state).move_to_layer(Layer::Top);
        assert_eq!(sent_to(&fake.requests(), surface), [(COMMIT, [0; 4])]);
    }

    #[test]
    fn dropping_a_backdrop_destroys_its_viewport_layer_surface_and_surface() {
        let fake = Fake::new();
        let backdrop = fake.backdrop();
        let (surface, viewport, layer_surface) = (
            id(&backdrop.surface),
            id(&backdrop.viewport),
            id(&backdrop.layer_surface),
        );
        fake.requests();

        drop(backdrop);

        let requests = fake.requests();
        assert_eq!(sent_to(&requests, viewport), [(DESTROY, [0; 4])]);
        assert_eq!(
            sent_to(&requests, layer_surface),
            [(LAYER_SURFACE_DESTROY, [0; 4])]
        );
        assert_eq!(sent_to(&requests, surface), [(DESTROY, [0; 4])]);
    }

    #[test]
    fn a_backdrop_owns_its_surface_and_layer_surface_only() {
        let fake = Fake::new();
        let state = state_with_backdrop(&fake);

        assert_eq!(state.backdrop_bar(&state.bars[0].surface), None);
        assert_eq!(state.backdrop_bar(&backdrop_of(&state).surface), Some(0));
        assert!(!backdrop_of(&state).is_layer_surface(&state.bars[0].layer_surface));
    }
}
