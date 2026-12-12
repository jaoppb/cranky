//! Pins how glyphs are composited: gradient text, and the alpha of fully covered pixels.
use super::sans_canvas;
use crate::adapters::tiny_skia::canvas::FontCache;
use crate::ports::canvas::Canvas;
use crate::ports::text::{TextFont, TextPlacement, TextRun};
use cranky_primitives::TextAlignment;
use cranky_primitives::color::{Color, DrawingColor};
use cranky_primitives::geometry::Position;
use tiny_skia::Pixmap;

/// A 100x100 pixmap after drawing "MW" at `origin` in a red-to-green gradient at `angle`.
fn gradient_text(origin: Position, angle: f32) -> Pixmap {
    let mut pixmap = Pixmap::new(100, 100).unwrap();
    let mut fonts = FontCache::new();
    let mut canvas = sans_canvas(&mut pixmap, &mut fonts);
    canvas.draw_text(
        TextRun::new(
            "MW",
            TextFont::new(None, None),
            DrawingColor::Gradient(vec![Color::rgb(255, 0, 0), Color::rgb(0, 255, 0)], angle),
        ),
        TextPlacement::new(origin, TextAlignment::default()),
    );
    drop(canvas);
    pixmap
}

/// One inked pixel: where it is and how much of each gradient stop it carries (the canvas
/// swaps red and blue, so the red stop is in the blue channel).
struct Ink {
    x: u32,
    y: u32,
    red: u32,
    green: u32,
}

impl Ink {
    /// The coordinate of the pixel along the gradient's direction.
    fn along(&self, angle: f32) -> u32 {
        if angle == 0.0 { self.x } else { self.y }
    }
}

/// The inked pixels of `pixmap`.
fn ink(pixmap: &Pixmap) -> Vec<Ink> {
    let width = pixmap.width();
    let mut inked = Vec::new();
    for (index, pixel) in (0_u32..).zip(pixmap.pixels()) {
        if pixel.alpha() > 0 {
            inked.push(Ink {
                x: index.checked_rem(width).unwrap_or(0),
                y: index.checked_div(width).unwrap_or(0),
                red: u32::from(pixel.blue()),
                green: u32::from(pixel.green()),
            });
        }
    }
    inked
}

/// The red and the green carried by the ink of `pixels`.
fn totals(pixels: &[&Ink]) -> (u64, u64) {
    let sum = |channel: fn(&Ink) -> u32| {
        pixels.iter().fold(0_u64, |total, pixel| {
            total.saturating_add(u64::from(channel(pixel)))
        })
    };
    (sum(|pixel| pixel.red), sum(|pixel| pixel.green))
}

/// The ink of `inked` before and after the middle of its extent along `angle`.
fn halves(inked: &[Ink], angle: f32) -> (Vec<&Ink>, Vec<&Ink>) {
    let low = inked.iter().map(|pixel| pixel.along(angle)).min().unwrap();
    let high = inked.iter().map(|pixel| pixel.along(angle)).max().unwrap();
    let middle = u32::midpoint(low, high);
    let start = inked.iter().filter(|pixel| pixel.along(angle) < middle);
    let end = inked.iter().filter(|pixel| pixel.along(angle) > middle);
    (start.collect(), end.collect())
}

/// The gradient spans the whole text run, in the canvas's own coordinates: wherever the text is
/// drawn, its ink goes from red to green along the gradient's direction, the end being at least
/// twice as much greener (relative to its red) as the start. This compares the two halves with
/// each other rather than with fixed colours, so it holds in any font, whose ink covers a
/// different part of the line box a gradient spans. A gradient anchored at the canvas origin
/// fails it away from the origin, where the whole text is one colour.
#[test]
fn test_canvas_draw_text_gradient() {
    for origin in [
        Position::new(10, 10),
        Position::new(40, 40),
        Position::new(5, 70),
    ] {
        for angle in [0.0, 90.0] {
            let inked = ink(&gradient_text(origin, angle));
            assert!(!inked.is_empty(), "no ink at {origin:?}, {angle}deg");
            let (start, end) = halves(&inked, angle);
            let ((red_start, green_start), (red_end, green_end)) = (totals(&start), totals(&end));
            assert!(
                green_end > 0
                    && red_start.saturating_mul(green_end)
                        > red_end.saturating_mul(green_start).saturating_mul(2),
                "no red to green at {origin:?}, {angle}deg: start {red_start}/{green_start}, end {red_end}/{green_end}"
            );
        }
    }
}

/// Asserts that the 40x40 pixels of `near` from (0, 0) are those of `far` from (40, 30).
fn assert_moved_by(near: &Pixmap, far: &Pixmap, angle: f32) {
    let near_cells = (0..40).flat_map(|y| (0..40).map(move |x| (x, y)));
    let far_cells = (30..70).flat_map(|y| (40..80).map(move |x| (x, y)));
    for ((x, y), (far_x, far_y)) in near_cells.zip(far_cells) {
        assert_eq!(
            near.pixel(x, y),
            far.pixel(far_x, far_y),
            "pixel ({x}, {y}) differs at {angle}deg"
        );
    }
}

/// Drawn anywhere, the text looks the same: moving it by whole pixels moves its pixels, colours
/// included. A gradient laid out around the canvas origin or the glyph's position fails this.
#[test]
fn test_canvas_draw_text_gradient_moves_with_the_text() {
    for angle in [0.0, 90.0] {
        let near = gradient_text(Position::new(10, 10), angle);
        let far = gradient_text(Position::new(50, 40), angle);
        assert_moved_by(&near, &far, angle);
    }
}

/// Coverage is scaled by 255, so a pixel the glyph covers fully keeps the paint's full alpha.
#[test]
fn test_canvas_draw_text_covers_whole_pixels_opaquely() {
    let mut pixmap = Pixmap::new(100, 100).unwrap();
    let mut fonts = FontCache::new();
    let mut canvas = sans_canvas(&mut pixmap, &mut fonts);
    canvas.draw_text(
        TextRun::new(
            "MW",
            TextFont::new(None, None),
            DrawingColor::Solid(Color::rgb(255, 255, 255)),
        ),
        TextPlacement::new(Position::new(10, 10), TextAlignment::default()),
    );
    drop(canvas);
    assert!(pixmap.pixels().iter().any(|pixel| pixel.alpha() == 255));
}
