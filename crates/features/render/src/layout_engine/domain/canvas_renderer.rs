//! Paints a laid-out `RenderNode` tree onto a canvas: backgrounds, borders, text, progress bars
//! and images, and places text leaves within their padded boxes.
use super::image_fit::fitted_area;
use super::render_node::RenderNode;
use super::scroll_box::overlaps;
use super::slider_painter::{SliderTrack, render_slider};
use crate::styling::domain::{BackgroundClip, ComputedStyle, DisplayMode, Orientation, Side};
use cranky_canvas::ports::canvas::Canvas;
use cranky_canvas::ports::draw::{
    BorderSide, BorderStroke, ImagePlacement, RgbaImage, RoundedRect,
};
use cranky_canvas::ports::text::{TextPlacement, TextRun};
use cranky_config::domain::{BorderRadius, BorderSize};
use cranky_primitives::TextAlignment;
use cranky_primitives::color::DrawingColor;
use cranky_primitives::geometry::{LogicalPx, Position, Rect, Size};
use cranky_primitives::numeric::{f32_to_u32, f64_to_i64};

/// A laid-out box and the computed style it is painted with.
#[derive(Debug, Clone, Copy)]
pub(super) struct StyledBox<'a> {
    rect: &'a Rect,
    style: &'a ComputedStyle,
}

impl<'a> StyledBox<'a> {
    pub(super) const fn new(rect: &'a Rect, style: &'a ComputedStyle) -> Self {
        Self { rect, style }
    }

    /// The laid-out box.
    pub(super) const fn rect(&self) -> &'a Rect {
        self.rect
    }

    /// The style the box is painted with.
    pub(super) const fn style(&self) -> &'a ComputedStyle {
        self.style
    }
}

/// How far a progress bar is filled, and in which direction the fill grows.
#[derive(Debug, Clone, Copy)]
pub(super) struct ProgressFill {
    value: f32,
    orientation: Orientation,
}

impl ProgressFill {
    /// How far the bar is filled, 0 to 1.
    pub(super) const fn value(self) -> f32 {
        self.value
    }

    /// The direction the fill grows in.
    pub(super) const fn orientation(self) -> Orientation {
        self.orientation
    }

    /// A fill of `value`, 0 to 1, growing along `orientation`.
    pub(super) const fn new(value: f32, orientation: Orientation) -> Self {
        Self { value, orientation }
    }
}

pub(super) fn draw_bg_and_border(
    canvas: &mut dyn Canvas,
    styled: StyledBox<'_>,
    bg_override: Option<&DrawingColor>,
) {
    let StyledBox { rect, style } = styled;
    let radius = LogicalPx::new(style.border_radius().map_or(0.0, BorderRadius::value));
    let shape = RoundedRect::new(*rect, radius);

    let background = bg_override.or_else(|| style.background());
    if let Some(color) = background {
        let painted = RoundedRect::new(background_area(*rect, style), radius);
        canvas.draw_rect(painted, color.clone());
    }
    if let Some(stroke) = border_of(style) {
        canvas.draw_border(shape, stroke);
    }
}

/// The part of `rect` the background of `style` covers: all of it, or what its border leaves
/// under `background-clip: padding-box`, in whole pixels.
fn background_area(rect: Rect, style: &ComputedStyle) -> Rect {
    if style.background_clip().unwrap_or_default() == BackgroundClip::BorderBox {
        return rect;
    }
    let width = |side| {
        let width = style.border_width(side).map_or(0.0, BorderSize::value);
        f32_to_u32(width.max(0.0).round())
    };
    let (left, top) = (width(Side::Left), width(Side::Top));
    let size = Size::new(
        rect.width()
            .saturating_sub(left.saturating_add(width(Side::Right))),
        rect.height()
            .saturating_sub(top.saturating_add(width(Side::Bottom))),
    );
    let inward = |edge: i32, inset: u32| edge.saturating_add(i32::try_from(inset).unwrap_or(0));
    let origin = Position::new(inward(rect.x(), left), inward(rect.y(), top));
    Rect::new(origin, size)
}

/// The border `style` draws, when a side of it has both a width and a colour.
fn border_of(style: &ComputedStyle) -> Option<BorderStroke> {
    let painted = |side| style.border_width(side).is_some() && style.border_color(side).is_some();
    let side = |side| {
        let width = style.border_width(side).map_or(0.0, BorderSize::value);
        BorderSide::new(LogicalPx::new(width), style.border_color(side).cloned())
    };
    Side::ALL
        .into_iter()
        .any(painted)
        .then(|| BorderStroke::from_sides(Side::ALL.map(side)))
}

fn render_progress(canvas: &mut dyn Canvas, styled: StyledBox<'_>, fill: ProgressFill) {
    draw_bg_and_border(canvas, styled, None);
    let StyledBox { rect, style } = styled;
    let fill_color = style.accent_color().or_else(|| style.color());
    let Some(fill_paint) = fill_color else {
        return;
    };

    let radius = LogicalPx::new(style.border_radius().map_or(0.0, BorderRadius::value));
    let track = RoundedRect::new(*rect, radius);
    if let Some(filled) = filled_part(track, fill) {
        canvas.draw_rect(filled, fill_paint.clone());
    }
}

/// The part of `track` that `fill` covers, its value clamped to 0..=1 and rounded to whole
/// pixels: from the left when horizontal, from the bottom when vertical. `None` when it rounds to
/// nothing.
pub(super) fn filled_part(track: RoundedRect, fill: ProgressFill) -> Option<RoundedRect> {
    let clamped = fill.value.clamp(0.0, 1.0);
    match fill.orientation {
        Orientation::Horizontal => {
            let fill_w = (track.width().value() * clamped).round();
            (fill_w > 0.0).then(|| track.with_width(LogicalPx::new(fill_w)))
        }
        Orientation::Vertical => {
            let fill_h = (track.height().value() * clamped).round();
            (fill_h > 0.0).then(|| track.with_bottom_height(LogicalPx::new(fill_h)))
        }
    }
}

fn render_text(
    canvas: &mut dyn Canvas,
    styled: StyledBox<'_>,
    text: &crate::vdom::domain::TextContent,
) {
    draw_bg_and_border(canvas, styled, None);
    let StyledBox { rect, style } = styled;
    let text_color = style.color().cloned().unwrap_or_else(|| {
        DrawingColor::Solid(cranky_primitives::color::Color::rgb(255, 255, 255))
    });
    let run = TextRun::new(text.as_str(), style.text_font(), text_color);
    let run = match style.wrapping() {
        Some(limit) => run.wrapped(limit),
        None => run,
    };
    canvas.draw_text(
        run,
        TextPlacement::new(text_origin(rect, style), text_alignment(rect, style)),
    );
}

/// Paints a container's background and border, then each of its `children` over it, in order.
/// A box that clips paints them inside `area` only, and not at all those wholly outside it.
fn render_container(
    canvas: &mut dyn Canvas,
    styled: StyledBox<'_>,
    (children, area): (&[RenderNode], Option<Rect>),
) {
    draw_bg_and_border(canvas, styled, None);
    let Some(area) = area else {
        for child in children {
            child.render_to_canvas(canvas);
        }
        return;
    };
    canvas.push_clip(area);
    for child in children.iter().filter(|child| overlaps(child.rect(), area)) {
        child.render_to_canvas(canvas);
    }
    canvas.pop_clip();
}

impl RenderNode {
    /// Paints this node and its descendants onto `canvas`, parents before children; a node
    /// with `display: none` paints neither itself nor them.
    pub fn render_to_canvas(&self, canvas: &mut dyn Canvas) {
        if self.style().display() == Some(DisplayMode::None) {
            return;
        }
        match self {
            Self::Flex {
                rect,
                children,
                style,
                ..
            }
            | Self::Grid {
                rect,
                children,
                style,
                ..
            } => {
                let content = (children.as_slice(), self.clip_box());
                render_container(canvas, StyledBox::new(rect, style), content);
            }
            Self::Progress { .. } | Self::Text { .. } => self.render_content(canvas),
            Self::Rect { .. } | Self::Module { .. } | Self::Image { .. } => self.render_box(canvas),
        }
    }

    /// Paints a progress bar or a text node; nothing for any other node.
    fn render_content(&self, canvas: &mut dyn Canvas) {
        match self {
            Self::Progress {
                rect,
                value,
                orientation,
                style,
                slider,
                ..
            } => {
                let styled = StyledBox::new(rect, style);
                let fill = ProgressFill::new(value.value(), *orientation);
                match slider {
                    Some(parts) => render_slider(canvas, SliderTrack { styled, fill }, parts),
                    None => render_progress(canvas, styled, fill),
                }
            }
            Self::Text {
                rect, text, style, ..
            } => render_text(canvas, StyledBox::new(rect, style), text),
            _ => {}
        }
    }

    /// Paints a rect (filled with its background, else its color), a module's host box or an
    /// image; nothing for any other node.
    fn render_box(&self, canvas: &mut dyn Canvas) {
        match self {
            Self::Rect { rect, style, .. } => {
                let fill = style.background().or_else(|| style.color());
                draw_bg_and_border(canvas, StyledBox::new(rect, style), fill);
            }
            Self::Module { rect, style, .. } => {
                draw_bg_and_border(canvas, StyledBox::new(rect, style), None);
            }
            Self::Image {
                rect,
                data,
                pixel_size,
                style,
                ..
            } => render_image(
                canvas,
                StyledBox::new(rect, style),
                RgbaImage::new(data, *pixel_size),
            ),
            _ => {}
        }
    }
}

/// Draws `image` fitted into its box as the style's `object-fit` says and clipped to the box
/// with the style's `border-radius`.
fn render_image(canvas: &mut dyn Canvas, styled: StyledBox<'_>, image: RgbaImage<'_>) {
    let fit = styled.style().object_fit().unwrap_or_default();
    let area = fitted_area(fit, *styled.rect(), image.size());
    let radius = LogicalPx::new(
        styled
            .style()
            .border_radius()
            .map_or(0.0, BorderRadius::value),
    );
    let clip = RoundedRect::new(*styled.rect(), radius);
    canvas.draw_image(image, ImagePlacement::new(area, clip));
}

/// An inset as whole pixels.
fn inset(edge: f64) -> u32 {
    u32::try_from(f64_to_i64(edge.max(0.0))).unwrap_or(0)
}

/// Where a text leaf's glyphs start: the box's origin moved in by its
/// padding and border, which layout already added to the box (see `tree_builder`).
fn text_origin(rect: &Rect, style: &ComputedStyle) -> Position {
    let insets = style.content_insets();
    let signed = |edge: f64| i32::try_from(inset(edge)).unwrap_or(0);
    Position::new(
        rect.x().saturating_add(signed(insets.left())),
        rect.y().saturating_add(signed(insets.top())),
    )
}

/// The width left for glyphs once layout's padding and border are taken off the box;
/// what `text-align` aligns within.
fn text_alignment(rect: &Rect, style: &ComputedStyle) -> TextAlignment {
    TextAlignment::new(
        style.text_align().unwrap_or_default(),
        style.content_width(rect.width()),
    )
}

#[cfg(test)]
mod tests {
    use super::super::render_node::RenderNode;
    use super::super::style::BoxMargin;
    use crate::styling::domain::BackgroundClip;
    use crate::styling::domain::Side;
    use crate::styling::domain::StyleWeight;
    use crate::styling::domain::{
        ComputedStyle, DisplayMode, ObjectFit, Orientation, ProgressValue,
    };
    use crate::vdom::domain::{NodePath, SurfaceSpace, TextContent};
    use cranky_canvas::ports::canvas::{CanvasCall, RecordingCanvas};
    use cranky_canvas::ports::draw::BorderSide;
    use cranky_config::domain::{
        AxisMargins, BorderRadius, BorderSize, FontFamily, FontSize, FontWeight,
    };
    use cranky_primitives::BinaryData;
    use cranky_primitives::color::{Color, DrawingColor};
    use cranky_primitives::geometry::LogicalPx;
    use cranky_primitives::geometry::{Position, Rect, Size};
    use cranky_primitives::{ModuleKey, ModuleName, ModuleOptions};
    use cranky_primitives::{TextAlign, TextAlignment};

    /// What painting `node` on a fresh canvas asked of it.
    fn painted(node: &RenderNode) -> RecordingCanvas {
        let mut canvas = RecordingCanvas::default();
        node.render_to_canvas(&mut canvas);
        canvas
    }

    /// A childless flex container laid out in `rect`.
    fn flex_node(rect: Rect, style: ComputedStyle) -> RenderNode {
        RenderNode::Flex {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect,
            children: vec![],
            style,
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// An image of `pixel_size` pixels, `data` holding them, laid out in `rect`.
    fn image_node(rect: Rect, data: Vec<u8>, pixel_size: Size) -> RenderNode {
        styled_image_node(rect, (data, pixel_size), ComputedStyle::default())
    }

    /// An image of `picture` (pixels, size) laid out in `rect`, styled with `style`.
    fn styled_image_node(rect: Rect, picture: (Vec<u8>, Size), style: ComputedStyle) -> RenderNode {
        RenderNode::Image {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect,
            data: BinaryData::new(picture.0),
            pixel_size: picture.1,
            style,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// An embedded module's host box.
    fn module_node(style: ComputedStyle) -> RenderNode {
        RenderNode::Module {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(0, 0), Size::new(10, 10)),
            key: ModuleKey::from_name(cranky_primitives::BarName::main(), ModuleName::new("clock")),
            options: ModuleOptions::default(),
            style,
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// A container with a background holding one text child, painted below the child.
    fn parent_of_text() -> RenderNode {
        let origin_box = Rect::new(Position::new(0, 0), Size::new(10, 10));
        let mut parent = flex_node(
            origin_box,
            styled(|style| style.set_background(solid(1, 1, 1))),
        );
        let RenderNode::Flex { children, .. } = &mut parent else {
            panic!("flex_node builds a flex container");
        };
        children.push(text_node(styled(|style| style.set_color(solid(0, 0, 0)))));
        parent
    }

    /// The default style changed by `change`.
    fn styled(change: impl FnOnce(&mut ComputedStyle)) -> ComputedStyle {
        let mut style = ComputedStyle::default();
        change(&mut style);
        style
    }

    #[test]
    fn test_render_to_canvas() {
        let origin_box = Rect::new(Position::new(0, 0), Size::new(10, 10));
        let progress = styled(|style| {
            style.set_background(solid(0, 0, 0));
            style.set_accent_color(solid(255, 0, 0));
        });
        let white = styled(|style| style.set_background(solid(255, 255, 255)));
        let dark_text = styled(|style| style.set_color(solid(0, 0, 0)));
        let cases: [(RenderNode, &[&str]); 4] = [
            (rect_node(white), &["rect"]),
            (text_node(dark_text), &["text"]),
            (
                progress_node(0.5, Orientation::Horizontal, progress),
                &["rect", "rect"],
            ),
            (
                image_node(origin_box, vec![0; 4], Size::new(1, 1)),
                &["image"],
            ),
        ];
        for (node, kinds) in cases {
            assert_eq!(painted(&node).kinds(), kinds);
        }
    }

    /// A container paints its box below its children, and a module host paints its box.
    #[test]
    fn test_boxes_paint_below_their_children() {
        let origin_box = Rect::new(Position::new(0, 0), Size::new(10, 10));
        let black = styled(|style| style.set_background(solid(0, 0, 0)));
        let module_host = styled(|style| style.set_background(solid(9, 9, 9)));
        let cases: [(RenderNode, &[&str]); 3] = [
            (flex_node(origin_box, black), &["rect"]),
            (module_node(module_host), &["rect"]),
            (parent_of_text(), &["rect", "text"]),
        ];
        for (node, kinds) in cases {
            assert_eq!(painted(&node).kinds(), kinds);
        }
    }

    /// `display: none` hides a whole subtree: layout gives it no box, and its text would
    /// otherwise still be drawn at its origin (#551).
    #[test]
    fn test_a_hidden_node_paints_neither_itself_nor_its_children() {
        let mut hidden_text = parent_of_text();
        let RenderNode::Flex { children, .. } = &mut hidden_text else {
            panic!("flex_node builds a flex container");
        };
        children.clear();
        children.push(text_node(styled(|style| {
            style.set_display(DisplayMode::None);
        })));
        assert_eq!(painted(&hidden_text).kinds(), ["rect"]);

        let mut hidden_parent = parent_of_text();
        let RenderNode::Flex { style, .. } = &mut hidden_parent else {
            panic!("flex_node builds a flex container");
        };
        style.set_display(DisplayMode::None);
        assert_eq!(painted(&hidden_parent).kinds(), [""; 0]);
    }

    fn text_node(style: ComputedStyle) -> RenderNode {
        RenderNode::Text {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(20, 30), Size::new(30, 20)),
            text: TextContent::new("7".to_string()),
            style,
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    /// Where the one text request `canvas` received was drawn, and how aligned.
    fn drawn_text(canvas: &RecordingCanvas) -> (Position, TextAlignment) {
        match canvas.calls() {
            [
                CanvasCall::Text {
                    position,
                    alignment,
                    ..
                },
            ] => (*position, *alignment),
            calls => panic!("expected exactly one text request, got {calls:?}"),
        }
    }

    #[test]
    fn test_text_is_drawn_inside_its_padding() {
        let mut padded = ComputedStyle::default();
        padded.set_padding(BoxMargin::new(
            AxisMargins::new(4.0, 4.0),
            AxisMargins::new(2.0, 2.0),
        ));
        let mut canvas = RecordingCanvas::default();
        text_node(padded).render_to_canvas(&mut canvas);
        assert_eq!(drawn_text(&canvas).0, Position::new(22, 34));

        let mut canvas = RecordingCanvas::default();
        text_node(ComputedStyle::default()).render_to_canvas(&mut canvas);
        assert_eq!(drawn_text(&canvas).0, Position::new(20, 30));
    }

    #[test]
    fn test_text_alignment_carries_style_align_and_padded_width() {
        let mut centered = ComputedStyle::default();
        centered.set_padding(BoxMargin::new(
            AxisMargins::new(4.0, 4.0),
            AxisMargins::new(2.0, 2.0),
        ));
        centered.set_text_align(TextAlign::Center);
        let mut canvas = RecordingCanvas::default();
        text_node(centered).render_to_canvas(&mut canvas);
        assert_eq!(
            drawn_text(&canvas).1,
            TextAlignment::new(TextAlign::Center, 26)
        );
    }

    /// Glyphs start inside the border and padding, and align over what is left of the box (#551).
    #[test]
    fn test_text_is_drawn_inside_its_border() {
        let mut bordered = ComputedStyle::default();
        for side in Side::ALL {
            bordered.set_border_width(side, BorderSize::new(3.0));
        }
        bordered.set_padding(BoxMargin::new(
            AxisMargins::new(4.0, 4.0),
            AxisMargins::new(2.0, 2.0),
        ));
        let mut canvas = RecordingCanvas::default();
        text_node(bordered).render_to_canvas(&mut canvas);
        let (position, alignment) = canvas
            .calls()
            .iter()
            .find_map(|call| match call {
                CanvasCall::Text {
                    position,
                    alignment,
                    ..
                } => Some((*position, *alignment)),
                _ => None,
            })
            .unwrap();
        assert_eq!(position, Position::new(25, 37));
        assert_eq!(alignment, TextAlignment::new(TextAlign::Left, 20));
    }

    #[test]
    fn test_text_alignment_defaults_to_left_over_full_box() {
        let mut canvas = RecordingCanvas::default();
        text_node(ComputedStyle::default()).render_to_canvas(&mut canvas);
        assert_eq!(
            drawn_text(&canvas).1,
            TextAlignment::new(TextAlign::Left, 30)
        );
    }

    fn solid(red: u8, green: u8, blue: u8) -> DrawingColor {
        DrawingColor::Solid(Color::rgb(red, green, blue))
    }

    /// A progress bar at (2, 4), 100x10 when horizontal and 10x100 when vertical.
    fn progress_node(value: f32, orientation: Orientation, style: ComputedStyle) -> RenderNode {
        let size = match orientation {
            Orientation::Horizontal => Size::new(100, 10),
            Orientation::Vertical => Size::new(10, 100),
        };
        RenderNode::Progress {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(2, 4), size),
            value: ProgressValue::new(value).unwrap(),
            orientation,
            slider: None,
            style,
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    #[test]
    fn test_background_and_border_fill_and_stroke_the_node_rect() {
        let mut style = ComputedStyle::default();
        style.set_background(solid(10, 20, 30));
        for side in Side::ALL {
            style.set_border_color(side, solid(40, 50, 60));
            style.set_border_width(side, BorderSize::new(2.0));
        }
        style.set_border_radius(BorderRadius::new(4.0));
        let node = flex_node(Rect::new(Position::new(3, 5), Size::new(40, 20)), style);
        assert_eq!(
            painted(&node).calls(),
            [
                CanvasCall::Rect {
                    area: [3.0, 5.0, 40.0, 20.0],
                    radius: 4.0,
                    color: solid(10, 20, 30),
                },
                CanvasCall::Border {
                    area: [3.0, 5.0, 40.0, 20.0],
                    radius: 4.0,
                    width: 2.0,
                    color: solid(40, 50, 60),
                },
            ]
        );
    }

    #[test]
    fn test_a_side_is_stroked_only_with_a_width_and_a_colour() {
        let mut style = ComputedStyle::default();
        style.set_border_width(Side::Bottom, BorderSize::new(2.0));
        style.set_border_color(Side::Top, solid(40, 50, 60));
        let rect = Rect::new(Position::new(0, 0), Size::new(40, 20));
        assert_eq!(painted(&flex_node(rect, style.clone())).calls(), []);

        style.set_border_color(Side::Bottom, solid(1, 2, 3));
        let side = |width, color| BorderSide::new(LogicalPx::new(width), color);
        assert_eq!(
            painted(&flex_node(rect, style)).calls(),
            [CanvasCall::Sides {
                area: [0.0, 0.0, 40.0, 20.0],
                radius: 0.0,
                sides: [
                    side(0.0, Some(solid(40, 50, 60))),
                    side(0.0, None),
                    side(2.0, Some(solid(1, 2, 3))),
                    side(0.0, None),
                ],
            }]
        );
    }

    #[test]
    fn test_a_padding_box_background_stops_at_the_border() {
        let mut style = ComputedStyle::default();
        style.set_background(solid(10, 20, 30));
        style.set_border_width(Side::Bottom, BorderSize::new(2.0));
        let rect = Rect::new(Position::new(0, 0), Size::new(40, 20));
        let painted_area = |style| match painted(&flex_node(rect, style)).calls() {
            [CanvasCall::Rect { area, .. }] => *area,
            calls => panic!("expected one rect: {calls:?}"),
        };
        assert_eq!(painted_area(style.clone()), [0.0, 0.0, 40.0, 20.0]);

        style.set_background_clip(BackgroundClip::PaddingBox);
        assert_eq!(painted_area(style), [0.0, 0.0, 40.0, 18.0]);
    }

    #[test]
    fn test_horizontal_progress_fills_from_the_left() {
        let mut style = ComputedStyle::default();
        style.set_accent_color(solid(200, 0, 0));
        style.set_border_radius(BorderRadius::new(3.0));
        let mut canvas = RecordingCanvas::default();
        progress_node(0.25, Orientation::Horizontal, style).render_to_canvas(&mut canvas);
        assert_eq!(
            canvas.calls(),
            [CanvasCall::Rect {
                area: [2.0, 4.0, 25.0, 10.0],
                radius: 3.0,
                color: solid(200, 0, 0),
            }]
        );
    }

    #[test]
    fn test_vertical_progress_fills_from_the_bottom() {
        let mut style = ComputedStyle::default();
        style.set_color(solid(0, 200, 0));
        let mut canvas = RecordingCanvas::default();
        progress_node(0.25, Orientation::Vertical, style).render_to_canvas(&mut canvas);
        assert_eq!(
            canvas.calls(),
            [CanvasCall::Rect {
                area: [2.0, 79.0, 10.0, 25.0],
                radius: 0.0,
                color: solid(0, 200, 0),
            }]
        );
    }

    #[test]
    fn test_progress_draws_no_fill_without_a_fill_color_or_value() {
        let mut background = ComputedStyle::default();
        background.set_background(solid(1, 2, 3));
        let mut canvas = RecordingCanvas::default();
        progress_node(0.5, Orientation::Horizontal, background).render_to_canvas(&mut canvas);
        assert_eq!(canvas.kinds(), ["rect"]);

        let mut accent = ComputedStyle::default();
        accent.set_accent_color(solid(200, 0, 0));
        for orientation in [Orientation::Horizontal, Orientation::Vertical] {
            let mut canvas = RecordingCanvas::default();
            progress_node(0.0, orientation, accent.clone()).render_to_canvas(&mut canvas);
            assert_eq!(canvas.calls(), Vec::new());
        }
    }

    #[test]
    fn test_text_carries_its_style_font_and_color() {
        let mut style = ComputedStyle::default();
        style.set_color(solid(10, 20, 30));
        style.set_font_family(FontFamily::new("Inter".to_string()));
        style.set_font_size(FontSize::new(13.0));
        style.set_font_weight(StyleWeight::Absolute(FontWeight::BOLD));
        let mut canvas = RecordingCanvas::default();
        text_node(style).render_to_canvas(&mut canvas);
        assert_eq!(
            canvas.calls(),
            [CanvasCall::Text {
                text: "7".to_string(),
                font_family: Some(FontFamily::new("Inter".to_string())),
                font_size: Some(FontSize::new(13.0)),
                font_weight: Some(FontWeight::BOLD),
                color: solid(10, 20, 30),
                position: Position::new(20, 30),
                alignment: TextAlignment::new(TextAlign::Left, 30),
            }]
        );
    }

    /// Text with no font or color of its own is drawn white in the default font.
    #[test]
    fn test_text_without_a_style_is_white_in_the_default_font() {
        let canvas = painted(&text_node(ComputedStyle::default()));
        let [
            CanvasCall::Text {
                font_family,
                font_size,
                color,
                ..
            },
        ] = canvas.calls()
        else {
            panic!("expected one text request, got {:?}", canvas.calls());
        };
        assert_eq!((font_family, font_size), (&None, &None));
        assert_eq!(color, &solid(255, 255, 255));
    }

    #[test]
    fn test_image_is_drawn_at_its_rect_from_its_pixels() {
        let rect = Rect::new(Position::new(6, 8), Size::new(30, 20));
        let image = image_node(rect, vec![0; 24], Size::new(3, 2));
        assert_eq!(
            painted(&image).calls(),
            [CanvasCall::Image {
                pixel_size: Size::new(3, 2),
                logical_size: Size::new(30, 20),
                position: Position::new(6, 8),
                clip: [6.0, 8.0, 30.0, 20.0],
                radius: 0.0,
            }]
        );
    }

    #[test]
    fn test_image_is_fitted_into_its_rect_and_clipped_to_it_with_the_border_radius() {
        let rect = Rect::new(Position::new(10, 20), Size::new(64, 64));
        let mut style = ComputedStyle::default();
        style.set_object_fit(ObjectFit::Cover);
        style.set_border_radius(BorderRadius::new(6.0));
        let image = styled_image_node(rect, (vec![0; 4], Size::new(200, 100)), style);
        assert_eq!(
            painted(&image).calls(),
            [CanvasCall::Image {
                pixel_size: Size::new(200, 100),
                logical_size: Size::new(128, 64),
                position: Position::new(-22, 20),
                clip: [10.0, 20.0, 64.0, 64.0],
                radius: 6.0,
            }]
        );
    }

    fn rect_node(style: ComputedStyle) -> RenderNode {
        RenderNode::Rect {
            path: NodePath::root_in(SurfaceSpace::Bar),
            node_key: None,
            rect: Rect::new(Position::new(6, 2), Size::new(30, 12)),
            style,
            on_click: None,
            on_hover: None,
            tooltip: None,
            popup: None,
            panel: None,
        }
    }

    #[test]
    fn test_rect_falls_back_to_its_color_when_it_has_no_background() {
        let mut colored = ComputedStyle::default();
        colored.set_color(solid(70, 80, 90));
        let mut canvas = RecordingCanvas::default();
        rect_node(colored.clone()).render_to_canvas(&mut canvas);
        assert_eq!(
            canvas.calls(),
            [CanvasCall::Rect {
                area: [6.0, 2.0, 30.0, 12.0],
                radius: 0.0,
                color: solid(70, 80, 90),
            }]
        );

        colored.set_background(solid(5, 6, 7));
        let mut canvas = RecordingCanvas::default();
        rect_node(colored).render_to_canvas(&mut canvas);
        assert_eq!(
            canvas.calls(),
            [CanvasCall::Rect {
                area: [6.0, 2.0, 30.0, 12.0],
                radius: 0.0,
                color: solid(5, 6, 7),
            }]
        );
    }

    #[test]
    fn test_text_paints_its_background_under_the_text() {
        let mut style = ComputedStyle::default();
        style.set_background(solid(9, 8, 7));
        let mut canvas = RecordingCanvas::default();
        text_node(style).render_to_canvas(&mut canvas);
        assert_eq!(canvas.kinds(), ["rect", "text"]);
    }
}
