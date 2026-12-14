//! Paints a slider: its track, the fill up to the value and the handle at its end.
use super::canvas_renderer::{ProgressFill, StyledBox, draw_bg_and_border, filled_part};
use super::styled_slider::StyledSlider;
use crate::styling::domain::{ComputedStyle, CssLength, Orientation};
use cranky_canvas::ports::canvas::Canvas;
use cranky_canvas::ports::draw::RoundedRect;
use cranky_config::domain::BorderRadius;
use cranky_primitives::geometry::{LogicalPx, Position, Rect, Size};
use cranky_primitives::numeric::f64_to_i64;

/// The side of a handle whose style sets no width or height, in logical pixels.
const DEFAULT_HANDLE_SIDE: f32 = 12.0;

/// A slider's laid-out track, its direction and how far along it the value is, 0 to 1.
#[derive(Debug, Clone, Copy)]
pub(super) struct SliderTrack<'a> {
    pub(super) styled: StyledBox<'a>,
    pub(super) fill: ProgressFill,
}

/// Paints the track with the style of the node, the fill over it up to the value and the handle
/// over both.
pub(super) fn render_slider(canvas: &mut dyn Canvas, track: SliderTrack<'_>, parts: &StyledSlider) {
    draw_bg_and_border(canvas, track.styled, None);
    paint_fill(canvas, track, parts.fill());
    let handle_rect = handle_rect(track, parts.handle());
    draw_bg_and_border(canvas, StyledBox::new(&handle_rect, parts.handle()), None);
}

/// Fills the track up to the value with the fill's background, else the node's `accent-color`,
/// else its `color`; a fill with a `border-radius` rounds its own corners.
fn paint_fill(canvas: &mut dyn Canvas, track: SliderTrack<'_>, fill_style: &ComputedStyle) {
    let node_style = track.styled.style();
    let paint = fill_style
        .background()
        .or_else(|| node_style.accent_color())
        .or_else(|| node_style.color());
    let Some(color) = paint else {
        return;
    };
    let radius = fill_style
        .border_radius()
        .or_else(|| node_style.border_radius())
        .map_or(0.0, BorderRadius::value);
    let shape = RoundedRect::new(*track.styled.rect(), LogicalPx::new(radius));
    if let Some(filled) = filled_part(shape, track.fill) {
        canvas.draw_rect(filled, color.clone());
    }
}

/// The side `length` asks for, or the default when it is not a pixel size.
fn side(length: Option<CssLength>) -> f64 {
    match length {
        Some(CssLength::Pixels(pixels)) => f64::from(pixels.max(0.0)),
        _ => f64::from(DEFAULT_HANDLE_SIDE),
    }
}

/// The box of the handle: centred on the value along the track and on the track across it, and
/// held inside the track at either end.
fn handle_rect(track: SliderTrack<'_>, handle_style: &ComputedStyle) -> Rect {
    let area = track.styled.rect();
    let across = Extent::of_x(area);
    let down = Extent::of_y(area);
    let width = side(handle_style.width());
    let height = side(handle_style.height());
    let fraction = f64::from(track.fill.value().clamp(0.0, 1.0));
    let (handle_x, handle_y) = match track.fill.orientation() {
        Orientation::Horizontal => (along(across, width, fraction), left_over(down, height)),
        Orientation::Vertical => (
            left_over(across, width),
            along(down, height, 1.0 - fraction),
        ),
    };
    let position = Position::new(round_i32(handle_x), round_i32(handle_y));
    Rect::new(position, Size::new(round_u32(width), round_u32(height)))
}

/// A track's extent along one axis: where it starts and how long it is.
#[derive(Debug, Clone, Copy)]
struct Extent {
    start: f64,
    length: f64,
}

impl Extent {
    /// The horizontal extent of `rect`.
    fn of_x(rect: &Rect) -> Self {
        Self {
            start: f64::from(rect.x()),
            length: f64::from(rect.width()),
        }
    }

    /// The vertical extent of `rect`.
    fn of_y(rect: &Rect) -> Self {
        Self {
            start: f64::from(rect.y()),
            length: f64::from(rect.height()),
        }
    }
}

/// The start of a handle `size` long centred `fraction` of the way along `extent`, held inside
/// it.
fn along(extent: Extent, size: f64, fraction: f64) -> f64 {
    let centred = extent.length.mul_add(fraction, extent.start) - size / 2.0;
    centred
        .min(extent.start + extent.length - size)
        .max(extent.start)
}

/// The start of a handle `size` wide centred across `extent`.
fn left_over(extent: Extent, size: f64) -> f64 {
    extent.start + (extent.length - size) / 2.0
}

fn round_i32(value: f64) -> i32 {
    i32::try_from(f64_to_i64(value.round())).unwrap_or(0)
}

fn round_u32(value: f64) -> u32 {
    u32::try_from(f64_to_i64(value.round())).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::super::render_node::RenderNode;
    use super::super::styled_slider::StyledSlider;
    use crate::styling::domain::{ComputedStyle, CssLength, Orientation, ProgressValue};
    use crate::vdom::domain::{NodePath, SliderRange, SliderSpec, SurfaceSpace};
    use cranky_canvas::ports::canvas::{CanvasCall, RecordingCanvas};
    use cranky_primitives::color::{Color, DrawingColor};
    use cranky_primitives::geometry::{Position, Rect, Size};

    fn solid(red: u8, green: u8, blue: u8) -> DrawingColor {
        DrawingColor::Solid(Color::rgb(red, green, blue))
    }

    /// A style with the background `color`, and a size when `side` is given.
    fn part(color: DrawingColor, side: Option<f32>) -> ComputedStyle {
        let mut style = ComputedStyle::default();
        style.set_background(color);
        if let Some(pixels) = side {
            style.set_width(CssLength::Pixels(pixels));
            style.set_height(CssLength::Pixels(pixels));
        }
        style
    }

    /// A slider at (2, 4), 100x10 when horizontal and 10x100 when vertical, filled to `value`,
    /// with a red track, a green fill and a blue handle of `handle_side` pixels.
    fn slider(value: f32, orientation: Orientation, handle_side: Option<f32>) -> RenderNode {
        slider_filled(
            (value, orientation),
            part(solid(0, 200, 0), None),
            handle_side,
        )
    }

    /// The slider `slider` makes, its fill styled `fill`.
    fn slider_filled(
        look: (f32, Orientation),
        fill: ComputedStyle,
        handle_side: Option<f32>,
    ) -> RenderNode {
        let (value, orientation) = look;
        let size = match orientation {
            Orientation::Horizontal => Size::new(100, 10),
            Orientation::Vertical => Size::new(10, 100),
        };
        let parts = StyledSlider::new(
            SliderSpec::new(SliderRange::default(), None),
            fill,
            part(solid(0, 0, 200), handle_side),
        );
        RenderNode::Progress {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(2, 4), size),
            value: ProgressValue::new(value).unwrap(),
            orientation,
            slider: Some(Box::new(parts)),
            style: part(solid(200, 0, 0), None),
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    fn rect(area: [f32; 4], color: DrawingColor) -> CanvasCall {
        CanvasCall::Rect {
            area,
            radius: 0.0,
            color,
        }
    }

    fn painted(node: &RenderNode) -> Vec<CanvasCall> {
        let mut canvas = RecordingCanvas::default();
        node.render_to_canvas(&mut canvas);
        canvas.calls().to_vec()
    }

    #[test]
    fn a_horizontal_slider_paints_track_fill_and_a_handle_at_the_end_of_the_fill() {
        let calls = painted(&slider(0.5, Orientation::Horizontal, Some(12.0)));
        assert_eq!(
            calls,
            [
                rect([2.0, 4.0, 100.0, 10.0], solid(200, 0, 0)),
                rect([2.0, 4.0, 50.0, 10.0], solid(0, 200, 0)),
                rect([46.0, 3.0, 12.0, 12.0], solid(0, 0, 200)),
            ]
        );
    }

    #[test]
    fn a_vertical_slider_fills_from_the_bottom_and_centres_the_handle_across() {
        let calls = painted(&slider(0.25, Orientation::Vertical, Some(12.0)));
        assert_eq!(
            calls,
            [
                rect([2.0, 4.0, 10.0, 100.0], solid(200, 0, 0)),
                rect([2.0, 79.0, 10.0, 25.0], solid(0, 200, 0)),
                rect([1.0, 73.0, 12.0, 12.0], solid(0, 0, 200)),
            ]
        );
    }

    #[test]
    fn the_handle_stays_inside_the_track_at_both_ends() {
        let empty = painted(&slider(0.0, Orientation::Horizontal, Some(12.0)));
        assert_eq!(
            empty.last(),
            Some(&rect([2.0, 3.0, 12.0, 12.0], solid(0, 0, 200)))
        );
        let full = painted(&slider(1.0, Orientation::Horizontal, Some(12.0)));
        assert_eq!(
            full.last(),
            Some(&rect([90.0, 3.0, 12.0, 12.0], solid(0, 0, 200)))
        );
        let bottom = painted(&slider(0.0, Orientation::Vertical, Some(12.0)));
        assert_eq!(
            bottom.last(),
            Some(&rect([1.0, 92.0, 12.0, 12.0], solid(0, 0, 200)))
        );
    }

    #[test]
    fn a_handle_without_a_size_is_twelve_pixels() {
        let calls = painted(&slider(0.5, Orientation::Horizontal, None));
        assert_eq!(
            calls.last(),
            Some(&rect([46.0, 3.0, 12.0, 12.0], solid(0, 0, 200)))
        );
    }

    #[test]
    fn a_fill_without_a_background_takes_the_accent_color_of_the_slider() {
        let mut node = slider_filled(
            (0.5, Orientation::Horizontal),
            ComputedStyle::default(),
            None,
        );
        if let RenderNode::Progress { style, .. } = &mut node {
            style.set_accent_color(solid(9, 9, 9));
        }
        let calls = painted(&node);
        assert_eq!(
            calls.get(1),
            Some(&rect([2.0, 4.0, 50.0, 10.0], solid(9, 9, 9)))
        );
    }
}
