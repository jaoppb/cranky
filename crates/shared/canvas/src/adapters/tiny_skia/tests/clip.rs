//! No draw leaves a pixel outside the clip in force, at a whole and at a fractional scale.
use super::target;
use crate::adapters::tiny_skia::canvas::{FontCache, TinySkiaCosmicCanvas};
use crate::ports::canvas::Canvas;
use crate::ports::draw::{BorderSide, BorderStroke, ImagePlacement, RgbaImage, RoundedRect};
use crate::ports::text::{Font, TextPlacement, TextRun};
use cranky_config::domain::{FontFamily, FontSize};
use cranky_primitives::color::{Color, DrawingColor};
use cranky_primitives::geometry::{LogicalPx, Position, Rect, Size};
use cranky_primitives::{TextAlign, TextAlignment};
use tiny_skia::Pixmap;

type Draw = fn(&mut TinySkiaCosmicCanvas<'_>);

fn area((x, y): (i32, i32), (width, height): (u32, u32)) -> Rect {
    Rect::new(Position::new(x, y), Size::new(width, height))
}

fn shape(bounds: Rect, radius: f32) -> RoundedRect {
    RoundedRect::new(bounds, LogicalPx::new(radius))
}

fn red() -> DrawingColor {
    DrawingColor::Solid(Color::rgb(255, 0, 0))
}

fn covering_rect(canvas: &mut TinySkiaCosmicCanvas<'_>) {
    canvas.draw_rect(shape(area((0, 0), (64, 48)), 0.0), red());
}

fn rounded_rect(canvas: &mut TinySkiaCosmicCanvas<'_>) {
    canvas.draw_rect(shape(area((0, 0), (30, 24)), 9.0), red());
}

fn even_border(canvas: &mut TinySkiaCosmicCanvas<'_>) {
    let stroke = BorderStroke::new(red(), LogicalPx::new(6.0));
    canvas.draw_border(shape(area((4, 4), (30, 24)), 0.0), stroke);
}

fn uneven_border(canvas: &mut TinySkiaCosmicCanvas<'_>) {
    let side = |width: f32, green: u8| {
        let color = DrawingColor::Solid(Color::rgb(255, green, 0));
        BorderSide::new(LogicalPx::new(width), Some(color))
    };
    let stroke =
        BorderStroke::from_sides([side(6.0, 0), side(8.0, 99), side(9.0, 0), side(5.0, 9)]);
    canvas.draw_border(shape(area((4, 4), (30, 24)), 3.0), stroke);
}

fn text(canvas: &mut TinySkiaCosmicCanvas<'_>) {
    let font = crate::ports::text::TextFont::default();
    let run = TextRun::new("MMMMMMMM", font, red());
    let placement =
        TextPlacement::new(Position::new(0, 4), TextAlignment::new(TextAlign::Left, 64));
    canvas.draw_text(run, placement);
}

fn image(canvas: &mut TinySkiaCosmicCanvas<'_>, radius: f32) {
    let pixels = [255_u8, 0, 0, 255].repeat(16);
    let bounds = area((0, 0), (32, 32));
    let placement = ImagePlacement::new(bounds, shape(bounds, radius));
    canvas.draw_image(RgbaImage::new(&pixels, Size::new(4, 4)), placement);
}

fn square_image(canvas: &mut TinySkiaCosmicCanvas<'_>) {
    image(canvas, 0.0);
}

fn round_image(canvas: &mut TinySkiaCosmicCanvas<'_>) {
    image(canvas, 12.0);
}

const DRAWS: [Draw; 7] = [
    covering_rect,
    rounded_rect,
    even_border,
    uneven_border,
    text,
    square_image,
    round_image,
];

/// A 96x72 pixmap after `draw` ran at `scale` inside `clips`, the outermost first.
fn clipped(scale: f32, clips: &[Rect], draw: Draw) -> Pixmap {
    let mut pixmap = Pixmap::new(96, 72).unwrap();
    let mut fonts = FontCache::new();
    let font = Font::new(
        FontFamily::new("sans-serif".to_string()),
        FontSize::new(14.0),
    );
    let mut canvas = TinySkiaCosmicCanvas::new(target(&mut pixmap, scale), &mut fonts, font);
    for clip in clips {
        canvas.push_clip(*clip);
    }
    draw(&mut canvas);
    drop(canvas);
    pixmap
}

/// The pixels that hold any paint.
fn painted_pixels(pixmap: &Pixmap) -> Vec<(u32, u32)> {
    (0..pixmap.height())
        .flat_map(|y| (0..pixmap.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| pixmap.pixel(x, y).is_some_and(|pixel| pixel.alpha() > 0))
        .collect()
}

#[test]
fn no_draw_paints_outside_the_clip_at_a_whole_or_fractional_scale() {
    // (7, 7, 15, 11) logical, in whole pixels at each scale.
    for (scale, columns, rows) in [(1.0, 7..22, 7..18), (1.5, 11..33, 11..27)] {
        for (index, draw) in DRAWS.into_iter().enumerate() {
            let pixmap = clipped(scale, &[area((7, 7), (15, 11))], draw);
            let pixels = painted_pixels(&pixmap);

            assert!(
                !pixels.is_empty(),
                "draw {index} at {scale} painted nothing"
            );
            let stray: Vec<_> = pixels
                .iter()
                .filter(|(x, y)| !columns.contains(x) || !rows.contains(y))
                .collect();
            assert!(stray.is_empty(), "draw {index} at {scale} left {stray:?}");
        }
    }
}

#[test]
fn a_clip_keeps_every_pixel_inside_it() {
    let pixmap = clipped(1.5, &[area((7, 7), (15, 11))], covering_rect);

    assert_eq!(painted_pixels(&pixmap).len(), 22 * 16);
}

#[test]
fn a_clip_inside_another_keeps_only_what_both_hold() {
    let clips = [area((4, 4), (10, 10)), area((10, 0), (20, 8))];
    let pixmap = clipped(1.0, &clips, covering_rect);

    assert_eq!(painted_pixels(&pixmap).len(), 4 * 4);
}

#[test]
fn clips_that_share_no_pixel_paint_nothing() {
    let clips = [area((0, 0), (10, 10)), area((20, 20), (10, 10))];

    for draw in DRAWS {
        assert_eq!(painted_pixels(&clipped(1.0, &clips, draw)).len(), 0);
    }
}

#[test]
fn popping_a_clip_restores_the_one_around_it() {
    let pixmap = clipped(1.0, &[area((0, 0), (10, 10))], |canvas| {
        canvas.push_clip(area((0, 0), (2, 2)));
        canvas.pop_clip();
        covering_rect(canvas);
    });

    assert_eq!(painted_pixels(&pixmap).len(), 100);
}
