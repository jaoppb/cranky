//! Borders with uneven sides: which pixels each side owns, as a browser shares them out.
use super::target;
use crate::adapters::tiny_skia::canvas::{FontCache, TinySkiaCosmicCanvas};
use crate::ports::canvas::{Canvas, CanvasCall, RecordingCanvas};
use crate::ports::draw::{BorderSide, BorderStroke, RoundedRect};
use crate::ports::text::Font;
use cranky_config::domain::{FontFamily, FontSize};
use cranky_primitives::color::{Color, DrawingColor};
use cranky_primitives::geometry::{LogicalPx, Position, Rect, Size};
use tiny_skia::Pixmap;

const RED: Color = Color::rgb(255, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 255);

/// A side `width` wide, painted `color` when given.
fn side(width: f32, color: Option<Color>) -> BorderSide {
    BorderSide::new(LogicalPx::new(width), color.map(DrawingColor::Solid))
}

fn bare() -> BorderSide {
    side(0.0, None)
}

/// A `width` by `height` box at the origin with corners of `radius`.
fn boxed(width: u32, height: u32, radius: f32) -> RoundedRect {
    let area = Rect::new(Position::new(0, 0), Size::new(width, height));
    RoundedRect::new(area, LogicalPx::new(radius))
}

/// The border `sides`, top first and clockwise, drawn around `shape` on a 40x40 pixmap.
fn drawn(shape: RoundedRect, sides: [BorderSide; 4]) -> Pixmap {
    let mut pixmap = Pixmap::new(40, 40).unwrap();
    let mut fonts = FontCache::new();
    let font = Font::new(
        FontFamily::new("sans-serif".to_string()),
        FontSize::new(14.0),
    );
    let mut canvas = TinySkiaCosmicCanvas::new(target(&mut pixmap, 1.0), &mut fonts, font);
    canvas.draw_border(shape, BorderStroke::from_sides(sides));
    drop(canvas);
    pixmap
}

/// The color of the pixel at `(x, y)`, or `None` when nothing was painted there. The canvas
/// writes BGRA, so red and blue are read swapped.
fn color_at(pixmap: &Pixmap, (x, y): (u32, u32)) -> Option<Color> {
    let Some(pixel) = pixmap.pixel(x, y) else {
        panic!("({x}, {y}) is outside the pixmap");
    };
    (pixel.alpha() > 0)
        .then(|| Color::rgb(pixel.blue(), pixel.green(), pixel.red()).with_alpha(pixel.alpha()))
}

#[test]
fn a_bottom_border_paints_only_the_bottom_rows() {
    let pixmap = drawn(
        boxed(40, 30, 0.0),
        [bare(), bare(), side(2.0, Some(RED)), bare()],
    );

    assert_eq!(color_at(&pixmap, (0, 28)), Some(RED));
    assert_eq!(color_at(&pixmap, (39, 29)), Some(RED));
    assert_eq!(color_at(&pixmap, (20, 27)), None);
    assert_eq!(color_at(&pixmap, (0, 0)), None);
    assert_eq!(color_at(&pixmap, (20, 30)), None);
}

#[test]
fn two_colors_meet_on_the_diagonal_of_their_corner() {
    let sides = [
        side(10.0, Some(RED)),
        bare(),
        bare(),
        side(10.0, Some(BLUE)),
    ];
    let pixmap = drawn(boxed(40, 40, 0.0), sides);

    assert_eq!(color_at(&pixmap, (8, 2)), Some(RED));
    assert_eq!(color_at(&pixmap, (2, 8)), Some(BLUE));
    assert_eq!(color_at(&pixmap, (20, 20)), None);
}

#[test]
fn an_unpainted_side_keeps_its_half_of_the_corner() {
    let sides = [side(10.0, Some(RED)), bare(), bare(), side(10.0, None)];
    let pixmap = drawn(boxed(40, 40, 0.0), sides);

    assert_eq!(color_at(&pixmap, (8, 2)), Some(RED));
    assert_eq!(color_at(&pixmap, (2, 8)), None);
}

#[test]
fn a_fully_transparent_side_draws_nothing() {
    let clear = Some(RED.with_alpha(0));
    let pixmap = drawn(
        boxed(40, 30, 0.0),
        [bare(), bare(), side(2.0, clear), bare()],
    );

    assert!(pixmap.data().iter().all(|&byte| byte == 0));
}

#[test]
fn two_sides_of_one_color_leave_no_seam_between_them() {
    let sides = [
        side(10.0, Some(RED)),
        side(4.0, Some(BLUE)),
        bare(),
        side(10.0, Some(RED)),
    ];
    let pixmap = drawn(boxed(40, 40, 0.0), sides);

    assert_eq!(color_at(&pixmap, (5, 5)), Some(RED));
    assert_eq!(color_at(&pixmap, (38, 20)), Some(BLUE));
}

#[test]
fn uneven_sides_of_one_color_fill_the_ring_and_not_the_content() {
    let sides = [
        side(2.0, Some(RED)),
        side(4.0, Some(RED)),
        side(6.0, Some(RED)),
        side(8.0, Some(RED)),
    ];
    let pixmap = drawn(boxed(40, 40, 0.0), sides);

    for inside_the_ring in [(20, 1), (37, 20), (20, 35), (7, 20), (0, 0), (39, 39)] {
        assert_eq!(
            color_at(&pixmap, inside_the_ring),
            Some(RED),
            "{inside_the_ring:?}"
        );
    }
    for inside_the_content in [(8, 2), (35, 2), (8, 33), (35, 33)] {
        assert_eq!(
            color_at(&pixmap, inside_the_content),
            None,
            "{inside_the_content:?}"
        );
    }
}

#[test]
fn a_radius_curves_a_border_on_one_side() {
    let pixmap = drawn(
        boxed(40, 30, 12.0),
        [bare(), bare(), side(4.0, Some(RED)), bare()],
    );

    assert_eq!(color_at(&pixmap, (20, 28)), Some(RED));
    assert_eq!(
        color_at(&pixmap, (0, 29)),
        None,
        "outside the rounded corner"
    );
    assert!(
        color_at(&pixmap, (3, 24)).is_some(),
        "the border follows the curve up"
    );
    assert_eq!(color_at(&pixmap, (20, 24)), None);
    assert_eq!(color_at(&pixmap, (20, 0)), None);
}

#[test]
fn widths_wider_than_the_box_are_shrunk_to_fill_it() {
    let sides = [side(30.0, Some(RED)), bare(), side(30.0, Some(RED)), bare()];
    let pixmap = drawn(boxed(40, 20, 0.0), sides);

    assert_eq!(color_at(&pixmap, (20, 0)), Some(RED));
    assert_eq!(color_at(&pixmap, (20, 19)), Some(RED));
    assert_eq!(color_at(&pixmap, (20, 20)), None);
}

#[test]
fn a_gradient_spans_the_whole_box_and_not_each_side() {
    let ramp = DrawingColor::Gradient(vec![RED, BLUE], 0.0);
    let painted = BorderSide::new(LogicalPx::new(4.0), Some(ramp));
    let pixmap = drawn(
        boxed(40, 40, 0.0),
        [painted.clone(), bare(), bare(), painted],
    );

    let (left, far) = (
        color_at(&pixmap, (1, 20)).unwrap(),
        color_at(&pixmap, (38, 1)).unwrap(),
    );
    assert!(left.red() > 200, "{left:?}");
    assert!(far.blue() > 200, "{far:?}");
}

#[test]
fn a_border_is_recorded_by_its_sides_unless_they_are_alike() {
    let mut canvas = RecordingCanvas::default();
    let under = side(2.0, Some(RED));
    let uneven = [bare(), bare(), under.clone(), bare()];

    canvas.draw_border(boxed(8, 8, 0.0), BorderStroke::from_sides(uneven.clone()));
    canvas.draw_border(
        boxed(8, 8, 0.0),
        BorderStroke::from_sides([under.clone(), under.clone(), under.clone(), under]),
    );

    assert_eq!(canvas.kinds(), ["sides", "border"]);
    assert!(matches!(&canvas.calls()[0], CanvasCall::Sides { sides, .. } if *sides == uneven));
}
