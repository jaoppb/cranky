//! Telling the configures an unmap made the compositor discard from the live ones.
//!
//! Unmapping a layer surface discards every configure it has not heard back about, and
//! acknowledging one is a protocol error. Such a configure may still be unread when the surface is
//! asked to map again, so what the surface is meant to do by then cannot tell it apart. Order can:
//! a `wl_display.sync` follows the unmap, and every configure read before its reply was sent
//! before the compositor saw that sync, so it is from before the unmap.
//!
//! Every other configure is live: it is acknowledged, whether or not the surface is to be shown,
//! and it holds until the surface is unmapped from a buffer. The compositor owes a surface that
//! never had a buffer no second one, so the next show attaches on the one it holds.

use super::state::WaylandState;
use super::types::{ConfigureGate, WaylandBar};
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_display::WlDisplay;
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;

/// Where the sync that follows an unmap is sent from.
#[derive(Debug)]
pub(super) struct SyncSource {
    display: WlDisplay,
    queue_handle: QueueHandle<WaylandState>,
}

impl SyncSource {
    pub(super) const fn new(display: WlDisplay, queue_handle: QueueHandle<WaylandState>) -> Self {
        Self {
            display,
            queue_handle,
        }
    }

    fn sync(&self) -> WlCallback {
        self.display.sync(&self.queue_handle, UnmapSync)
    }
}

/// Marks the `wl_callback` of an unmap's sync.
pub(super) struct UnmapSync;

/// Whether a layer surface has a buffer.
#[derive(Debug, Default, PartialEq, Eq)]
enum Content {
    #[default]
    Empty,
    Buffer,
}

/// What a layer surface holds, the configure it may be attached on and the barrier its last
/// unmap raised.
#[derive(Debug, Default)]
pub(super) struct LayerContent {
    content: Content,
    /// Whether a live configure was acknowledged since the surface was last unmapped from a
    /// buffer.
    configure: ConfigureGate,
    /// Known from the first configure on, which every buffer comes after.
    syncs: Option<SyncSource>,
    /// The sync sent after the last unmap, until the compositor replies.
    barrier: Option<WlCallback>,
}

impl LayerContent {
    /// Records that a buffer was attached.
    pub(super) const fn attached(&mut self) {
        self.content = Content::Buffer;
    }

    /// Whether the surface has a buffer.
    pub(super) fn has_buffer(&self) -> bool {
        self.content == Content::Buffer
    }

    /// Whether a buffer may be attached now, on a configure already acknowledged.
    pub(super) const fn holds_configure(&self) -> bool {
        self.configure.is_configured()
    }

    /// Whether any configure was ever acknowledged, so none of the surface's creation is still
    /// to be read.
    pub(super) const fn was_configured(&self) -> bool {
        self.syncs.is_some()
    }

    /// Records that the null buffer was just committed. When there was a buffer to take away, the
    /// configure goes with it and the barrier is raised: a surface that never had one stays
    /// configured, and the compositor discards nothing.
    pub(super) fn unmapped(&mut self) {
        if std::mem::take(&mut self.content) == Content::Buffer {
            self.configure = ConfigureGate::Pending;
            self.barrier = self.syncs.as_ref().map(SyncSource::sync);
        }
    }

    /// Takes the barrier down when `callback` is the reply it waits for; the reply to the sync of
    /// an earlier unmap leaves it up.
    fn lift(&mut self, callback: &WlCallback) {
        if self.barrier.as_ref() == Some(callback) {
            self.barrier = None;
        }
    }

    /// The sync the barrier waits for, which tests answer.
    #[cfg(test)]
    pub(super) const fn barrier(&self) -> Option<&WlCallback> {
        self.barrier.as_ref()
    }
}

impl WaylandState {
    /// Whether a configure of `layer_surface`, a bar's or a backdrop's, is one the compositor
    /// still knows; `false` for one sent before that surface was last unmapped. A live one is to
    /// be acknowledged: the surface holds it, with `syncs` for its next unmap.
    pub(super) fn admits_configure(
        &mut self,
        layer_surface: &ZwlrLayerSurfaceV1,
        syncs: SyncSource,
    ) -> bool {
        let found = self
            .bars
            .iter_mut()
            .find_map(|bar| content_of(bar, layer_surface));
        let Some(content) = found else {
            return true;
        };
        if content.barrier.is_some() {
            return false;
        }
        content.syncs = Some(syncs);
        content.configure.mark_configured();
        true
    }

    fn lift_barriers(&mut self, callback: &WlCallback) {
        for bar in &mut self.bars {
            lift_bar(bar, callback);
        }
    }
}

/// The content of the layer surface of `bar`, or of its backdrop, that `layer_surface` is.
fn content_of<'a>(
    bar: &'a mut WaylandBar,
    layer_surface: &ZwlrLayerSurfaceV1,
) -> Option<&'a mut LayerContent> {
    if &bar.layer_surface == layer_surface {
        return Some(&mut bar.canvas.content);
    }
    bar.backdrop
        .as_mut()
        .filter(|backdrop| backdrop.is_layer_surface(layer_surface))
        .map(|backdrop| &mut backdrop.content)
}

fn lift_bar(bar: &mut WaylandBar, callback: &WlCallback) {
    bar.canvas.content.lift(callback);
    if let Some(backdrop) = bar.backdrop.as_mut() {
        backdrop.content.lift(callback);
    }
}

impl Dispatch<WlCallback, UnmapSync> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &WlCallback,
        event: wl_callback::Event,
        _data: &UnmapSync,
        _conn: &Connection,
        _queue_handle: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_callback::Event::Done { .. }) {
            state.lift_barriers(proxy);
        }
    }
}
