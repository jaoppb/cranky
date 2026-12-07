//! The fixture's floating-surface show requests.

use cranky_primitives::render::RenderBuffer;
use cranky_render::layout_engine::domain::{FloatingKind, ShowFloating};

/// A request to show `buffer` as `kind`, nested in `parent`, at the buffer's
/// own size, with no monitor, no anchor rect and no offset of its own.
pub(in crate::adapters::wayland::adapters::wayland) fn show_request(
    kind: FloatingKind,
    buffer: RenderBuffer,
    parent: Option<FloatingKind>,
) -> ShowFloating {
    let logical_size = *buffer.size();
    ShowFloating::new(kind, buffer, logical_size).with_parent(parent)
}
