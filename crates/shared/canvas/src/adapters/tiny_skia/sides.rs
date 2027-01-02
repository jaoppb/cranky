//! Borders whose four sides differ: the ring between the box and its content box, shared out
//! among the sides along the diagonals of its corners, as a browser draws them.
use super::canvas::TinySkiaCosmicCanvas;
use super::clip::ClipStack;
use super::draw::scaled_rect;
use super::paint::get_paint;
use crate::ports::draw::{BorderSide, BorderStroke, RoundedRect};
use cranky_primitives::color::DrawingColor;
use cranky_primitives::geometry::Scale;
use tiny_skia::{FillRule, Mask, Paint, Path, PathBuilder, PixmapMut, Rect, Transform};

/// The top, right, bottom and left widths of a border in physical pixels.
#[derive(Clone, Copy)]
struct Widths {
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
}

impl Widths {
    /// The widths of `sides` at `scale`, opposite sides shrunk together when they would not fit
    /// in `outer`.
    fn fitted(sides: &[BorderSide; 4], scale: Scale, outer: Rect) -> Self {
        let [top, right, bottom, left] = sides
            .each_ref()
            .map(|side| side.width().apply_scale(scale).value().max(0.0));
        let across = fit(left + right, outer.width());
        let down = fit(top + bottom, outer.height());
        Self {
            top: top * down,
            right: right * across,
            bottom: bottom * down,
            left: left * across,
        }
    }

    const fn each(self) -> [f32; 4] {
        [self.top, self.right, self.bottom, self.left]
    }
}

/// The factor that brings `total` within `room`, 1 when it already is.
fn fit(total: f32, room: f32) -> f32 {
    if total > room { room / total } else { 1.0 }
}

/// A box and the radii of its corners, top left first and clockwise, each as (across, down).
#[derive(Clone, Copy)]
struct Outline {
    area: Rect,
    radii: [(f32, f32); 4],
}

impl Outline {
    /// The content edge of a border of `widths` inside `self`: each corner keeps what its
    /// radius has left after the two widths that meet there.
    fn inner(self, widths: Widths) -> Option<Self> {
        let Widths {
            top,
            right,
            bottom,
            left,
        } = widths;
        let area = Rect::from_ltrb(
            self.area.left() + left,
            self.area.top() + top,
            self.area.right() - right,
            self.area.bottom() - bottom,
        )?;
        let [first, second, third, fourth] = self.radii;
        let shrunk = |(across, down): (f32, f32), (side, edge): (f32, f32)| {
            ((across - side).max(0.0), (down - edge).max(0.0))
        };
        let radii = [
            shrunk(first, (left, top)),
            shrunk(second, (right, top)),
            shrunk(third, (right, bottom)),
            shrunk(fourth, (left, bottom)),
        ];
        Some(Self { area, radii })
    }

    /// Adds the closed outline to `builder`, a corner with a radius of 0 either way being square.
    fn trace(self, builder: &mut PathBuilder) {
        let (left, top) = (self.area.left(), self.area.top());
        let (right, bottom) = (self.area.right(), self.area.bottom());
        let [first, second, third, fourth] = self.radii.map(squared);
        builder.move_to(left + first.0, top);
        builder.line_to(right - second.0, top);
        builder.quad_to(right, top, right, top + second.1);
        builder.line_to(right, bottom - third.1);
        builder.quad_to(right, bottom, right - third.0, bottom);
        builder.line_to(left + fourth.0, bottom);
        builder.quad_to(left, bottom, left, bottom - fourth.1);
        builder.line_to(left, top + first.1);
        builder.quad_to(left, top, left + first.0, top);
        builder.close();
    }
}

/// `radius`, or a square corner when it has no room across or down.
fn squared(radius: (f32, f32)) -> (f32, f32) {
    if radius.0 > 0.0 && radius.1 > 0.0 {
        radius
    } else {
        (0.0, 0.0)
    }
}

/// The ring a border of `widths` covers inside `outer`, to be filled even-odd.
fn ring(outer: Outline, widths: Widths) -> Option<Path> {
    let mut builder = PathBuilder::new();
    outer.trace(&mut builder);
    if let Some(inner) = outer.inner(widths) {
        inner.trace(&mut builder);
    }
    builder.finish()
}

/// The share of `outer` each side owns, top first and clockwise: the box split along the
/// lines that run from its corners through the corners of the content box.
fn wedges(outer: Rect, widths: Widths) -> [[(f32, f32); 4]; 4] {
    let Widths {
        top,
        right,
        bottom,
        left,
    } = widths;
    // How far the diagonals run before two of them meet.
    let reach = |room: f32, total: f32| if total > 0.0 { room / total } else { f32::MAX };
    let run = reach(outer.width(), left + right).min(reach(outer.height(), top + bottom));
    let top_left = (outer.left(), outer.top());
    let top_right = (outer.right(), outer.top());
    let bottom_right = (outer.right(), outer.bottom());
    let bottom_left = (outer.left(), outer.bottom());
    let inward = |(x, y): (f32, f32), (across, down): (f32, f32)| {
        (across.mul_add(run, x), down.mul_add(run, y))
    };
    let first = inward(top_left, (left, top));
    let second = inward(top_right, (-right, top));
    let third = inward(bottom_right, (-right, -bottom));
    let fourth = inward(bottom_left, (left, -bottom));
    [
        [top_left, top_right, second, first],
        [top_right, bottom_right, third, second],
        [bottom_right, bottom_left, fourth, third],
        [bottom_left, top_left, first, fourth],
    ]
}

/// Whether `color` changes any pixel it is painted on.
const fn shows(color: &DrawingColor) -> bool {
    !matches!(color, DrawingColor::Solid(solid) if solid.alpha() == 0)
}

/// One side to draw: its paint and the share of the box it owns.
struct Share<'a> {
    color: Option<&'a DrawingColor>,
    wedge: [(f32, f32); 4],
}

/// The sides of `border` that have a width, each with its share of `outer`.
fn shares(border: &BorderStroke, outer: Rect, widths: Widths) -> Vec<Share<'_>> {
    border
        .sides()
        .iter()
        .zip(wedges(outer, widths))
        .zip(widths.each())
        .filter(|(_, width)| *width > 0.0)
        .map(|((side, wedge), _)| Share {
            color: side.color(),
            wedge,
        })
        .collect()
}

/// The paints of `shares` that show, each once.
fn paints<'a>(shares: &[Share<'a>]) -> Vec<&'a DrawingColor> {
    let mut paints: Vec<&DrawingColor> = Vec::new();
    for color in shares.iter().filter_map(|share| share.color) {
        if shows(color) && !paints.contains(&color) {
            paints.push(color);
        }
    }
    paints
}

/// A mask of the wedges painted `color`, taken together so no seam shows between two of them.
fn mask_of(shares: &[Share<'_>], color: &DrawingColor, surface: (u32, u32)) -> Option<Mask> {
    let mut builder = PathBuilder::new();
    for share in shares.iter().filter(|share| share.color == Some(color)) {
        let [start, rest @ ..] = share.wedge;
        builder.move_to(start.0, start.1);
        for (x, y) in rest {
            builder.line_to(x, y);
        }
        builder.close();
    }
    let mut mask = Mask::new(surface.0, surface.1)?;
    mask.fill_path(
        &builder.finish()?,
        FillRule::Winding,
        true,
        Transform::identity(),
    );
    Some(mask)
}

fn fill_ring(pixmap: &mut PixmapMut<'_>, (path, paint): (&Path, &Paint<'_>), mask: Option<&Mask>) {
    pixmap.fill_path(path, paint, FillRule::EvenOdd, Transform::identity(), mask);
}

/// The outer edge of a border: `area`, its corners rounded by `radius` as far as it holds it.
fn outer_outline(area: Rect, radius: f32) -> Outline {
    let radius = radius.min(area.width() / 2.0).min(area.height() / 2.0);
    Outline {
        area,
        radii: [(radius, radius); 4],
    }
}

/// Fills the ring `path` side by side, each paint through a mask of the shares painted it, or
/// with none when every side with a width has the one paint.
fn paint_sides(
    (pixmap, clips): (&mut PixmapMut<'_>, &ClipStack),
    (path, area): (&Path, Rect),
    shares: &[Share<'_>],
) {
    let colors = paints(shares);
    let whole = colors.len() == 1
        && shares
            .iter()
            .all(|share| share.color == colors.first().copied());
    let surface = (pixmap.width(), pixmap.height());
    for color in colors {
        let own = clips.narrowed((!whole).then(|| mask_of(shares, color, surface)).flatten());
        let mask = own.as_ref().or_else(|| clips.mask());
        fill_ring(pixmap, (path, &get_paint(color, area)), mask);
    }
}

impl TinySkiaCosmicCanvas<'_> {
    /// Draws a border whose sides differ in width or paint. A gradient spans the whole box, as a
    /// `border-image` does.
    pub(super) fn draw_sides(&mut self, shape: RoundedRect, border: &BorderStroke) {
        let scale = self.scale;
        let Some(pixmap) = &mut self.pixmap else {
            return;
        };
        let Some(area) = scaled_rect(&shape, scale) else {
            return;
        };
        let widths = Widths::fitted(border.sides(), scale, area);
        let outer = outer_outline(area, shape.radius().apply_scale(scale).value());
        if let Some(path) = ring(outer, widths) {
            let drawn = shares(border, area, widths);
            paint_sides((pixmap, &self.clips), (&path, area), &drawn);
        }
    }
}
