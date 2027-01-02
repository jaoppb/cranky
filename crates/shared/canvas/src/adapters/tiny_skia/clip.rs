//! The clips a canvas draws inside, each as the mask tiny-skia paints through.
use super::draw::{scaled_coordinate, scaled_length};
use cranky_primitives::geometry::{Rect as LogicalRect, Scale};
use tiny_skia::{FillRule, Mask, PathBuilder, Rect, Transform};

/// One clip: what is left of the surface inside it and every clip around it.
struct Clip {
    /// The visible rectangle in whole physical pixels, `None` when nothing is.
    area: Option<Rect>,
    /// A mask of `area`, `None` when the surface has no mask to make.
    mask: Option<Mask>,
}

/// The clips in force, the innermost last.
#[derive(Default)]
pub(super) struct ClipStack {
    clips: Vec<Clip>,
}

impl ClipStack {
    /// Narrows what is visible to `area` at `scale`, on a `surface` of (width, height) pixels.
    ///
    /// The edges are rounded to whole pixels, so a clip never paints a blend outside itself.
    pub(super) fn push(&mut self, (area, scale): (LogicalRect, Scale), surface: (u32, u32)) {
        let visible = self.clips.last().map_or_else(
            || snapped(area, scale),
            |outer| {
                outer
                    .area
                    .and_then(|outer| intersection(outer, area, scale))
            },
        );
        self.clips.push(Clip {
            area: visible,
            mask: mask_covering(visible, surface),
        });
    }

    /// Drops the innermost clip.
    pub(super) fn pop(&mut self) {
        self.clips.pop();
    }

    /// The mask every draw goes through, if anything clips.
    pub(super) fn mask(&self) -> Option<&Mask> {
        self.clips.last().and_then(|clip| clip.mask.as_ref())
    }

    /// The mask `own`, made for a single draw, cut down to what the clips leave visible.
    pub(super) fn narrowed(&self, own: Option<Mask>) -> Option<Mask> {
        let mut mask = own?;
        if let Some(clip) = self.clips.last() {
            cut(&mut mask, clip.area);
        }
        Some(mask)
    }
}

/// Keeps of `mask` only what `area` holds, nothing when there is none.
fn cut(mask: &mut Mask, area: Option<Rect>) {
    match area.map(PathBuilder::from_rect) {
        Some(path) => {
            mask.intersect_path(&path, FillRule::Winding, false, Transform::identity());
        }
        None => mask.clear(),
    }
}

/// A mask of a `surface` of (width, height) pixels that lets `area` through.
fn mask_covering(area: Option<Rect>, surface: (u32, u32)) -> Option<Mask> {
    let mut mask = Mask::new(surface.0, surface.1)?;
    if let Some(path) = area.map(PathBuilder::from_rect) {
        mask.fill_path(&path, FillRule::Winding, false, Transform::identity());
    }
    Some(mask)
}

/// `area` in physical pixels at `scale`, its edges rounded, or `None` when it covers none.
fn snapped(area: LogicalRect, scale: Scale) -> Option<Rect> {
    let left = scaled_coordinate(area.x(), scale);
    let top = scaled_coordinate(area.y(), scale);
    let right = left + scaled_length(area.width(), scale);
    let bottom = top + scaled_length(area.height(), scale);
    Rect::from_ltrb(left.round(), top.round(), right.round(), bottom.round())
        .filter(|rect| rect.width() >= 1.0 && rect.height() >= 1.0)
}

/// The part of `area` inside `outer`, or `None` when they share no pixel.
fn intersection(outer: Rect, area: LogicalRect, scale: Scale) -> Option<Rect> {
    let inner = snapped(area, scale)?;
    Rect::from_ltrb(
        outer.left().max(inner.left()),
        outer.top().max(inner.top()),
        outer.right().min(inner.right()),
        outer.bottom().min(inner.bottom()),
    )
    .filter(|rect| rect.width() >= 1.0 && rect.height() >= 1.0)
}
