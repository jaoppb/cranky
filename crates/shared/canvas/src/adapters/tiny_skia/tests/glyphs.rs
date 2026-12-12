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

/// Whether the ink of `pixels` carries more than twice as much of `stop` as of the other.
fn is_mostly(pixels: &[&Ink], stop: Stop) -> bool {
    let red = pixels
        .iter()
        .fold(0_u32, |sum, pixel| sum.saturating_add(pixel.red));
    let green = pixels
        .iter()
        .fold(0_u32, |sum, pixel| sum.saturating_add(pixel.green));
    match stop {
        Stop::Red => red > green.saturating_mul(2),
        Stop::Green => green > red.saturating_mul(2),
    }
}

/// A stop of the gradient the tests draw.
#[derive(Clone, Copy)]
enum Stop {
    Red,
    Green,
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
/// drawn, the first half of its ink is mostly red and the second half mostly green, along the
/// gradient's direction. A gradient laid out around the canvas origin, or around each glyph's
/// box, fails this.
#[test]
fn test_canvas_draw_text_gradient() {
    for origin in [
        Position::new(0, 0),
        Position::new(40, 40),
        Position::new(5, 70),
    ] {
        for angle in [0.0, 90.0] {
            let inked = ink(&gradient_text(origin, angle));
            assert!(!inked.is_empty(), "no ink at {origin:?}, {angle}deg");
            let (start, end) = halves(&inked, angle);
            assert!(
                is_mostly(&start, Stop::Red),
                "start not red at {origin:?}, {angle}deg"
            );
            assert!(
                is_mostly(&end, Stop::Green),
                "end not green at {origin:?}, {angle}deg"
            );
        }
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
