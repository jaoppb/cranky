//! The drawing surface a render pipeline paints into, and the factory that makes one for each
//! buffer.
use super::draw::{BorderSide, BorderStroke, ImagePlacement, PaintTarget, RgbaImage, RoundedRect};
use super::text::{Font, TextPlacement, TextRun};
use cranky_config::domain::{FontFamily, FontSize, FontWeight};
use cranky_primitives::TextAlignment;
use cranky_primitives::color::DrawingColor;
use cranky_primitives::geometry::Scale;
use cranky_primitives::geometry::{LogicalPx, Position, Rect, Size};

/// Makes the canvas and text measurer a render pipeline needs, from shared font state so text
/// measures as it draws.
pub trait CanvasFactory: Send + Sync + Clone {
    /// A canvas that paints into `target` with `font` as the default font.
    #[must_use]
    fn create_canvas<'a>(&'a mut self, target: PaintTarget<'a>, font: Font) -> impl Canvas + 'a;

    /// A measurer that sizes text with the fonts, scale and default font a canvas from this
    /// factory draws it with.
    #[must_use]
    fn create_text_measurer(
        &mut self,
        scale: Scale,
        font: Font,
    ) -> impl crate::ports::text::TextMeasurer + '_;
}

/// The drawing operations the paint step issues for each laid-out node, given in logical pixels.
pub trait Canvas: Send + Sync {
    /// Fill `shape` with `color`.
    fn draw_rect(&mut self, shape: RoundedRect, color: DrawingColor);

    /// Draw the border `stroke` describes along the inside edge of `shape`, as a browser does:
    /// uneven sides meet in diagonal corners and curve with the radius.
    fn draw_border(&mut self, shape: RoundedRect, stroke: BorderStroke);

    /// Draw `run` starting at `placement.origin()`, shifted within
    /// `placement.alignment().available_width()` per its `align()`.
    fn draw_text(&mut self, run: TextRun<'_>, placement: TextPlacement);

    /// Draw `image` stretched over `placement.area()`, keeping only what falls inside
    /// `placement.clip()`.
    fn draw_image(&mut self, image: RgbaImage<'_>, placement: ImagePlacement);

    /// Keep every draw until the matching [`Self::pop_clip`] inside `area` and inside the clips
    /// already in force.
    fn push_clip(&mut self, area: Rect);

    /// End the clip of the last [`Self::push_clip`].
    fn pop_clip(&mut self);
}

/// One request a [`RecordingCanvas`] received, with the values it was given; areas are
/// `[x, y, width, height]` in logical pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum CanvasCall {
    /// A filled rounded rectangle.
    Rect {
        /// The rectangle as `[x, y, width, height]` in logical pixels.
        area: [f32; 4],
        /// The corner radius in logical pixels.
        radius: f32,
        /// The fill.
        color: DrawingColor,
    },
    /// A border whose four sides are not all alike.
    Sides {
        /// The bordered box as `[x, y, width, height]` in logical pixels.
        area: [f32; 4],
        /// The corner radius in logical pixels.
        radius: f32,
        /// The top, right, bottom and left sides.
        sides: [BorderSide; 4],
    },
    /// A rounded border with four equal sides.
    Border {
        /// The bordered box as `[x, y, width, height]` in logical pixels.
        area: [f32; 4],
        /// The corner radius in logical pixels.
        radius: f32,
        /// The stroke width in logical pixels.
        width: f32,
        /// The stroke color.
        color: DrawingColor,
    },
    /// A run of text.
    Text {
        /// The text drawn.
        text: String,
        /// The family the text asked for, if any.
        font_family: Option<FontFamily>,
        /// The size the text asked for, if any.
        font_size: Option<FontSize>,
        /// The weight the text asked for, if any.
        font_weight: Option<FontWeight>,
        /// The text color.
        color: DrawingColor,
        /// The origin of the text's box.
        position: Position,
        /// How the text aligns within its box.
        alignment: TextAlignment,
    },
    /// An image stretched over an area and clipped to a rounded box.
    Image {
        /// The size of the image in physical pixels.
        pixel_size: Size,
        /// The size of the area it was stretched over in logical pixels.
        logical_size: Size,
        /// The top-left corner of that area.
        position: Position,
        /// The box the image is clipped to as `[x, y, width, height]` in logical pixels.
        clip: [f32; 4],
        /// The corner radius of that clip box in logical pixels.
        radius: f32,
    },
    /// The start of a clip.
    PushClip {
        /// The visible box as `[x, y, width, height]` in logical pixels.
        area: [f32; 4],
    },
    /// The end of the last clip.
    PopClip,
}

impl CanvasCall {
    /// The request's name, for asserting on which requests were made.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Rect { .. } => "rect",
            Self::Sides { .. } => "sides",
            Self::Border { .. } => "border",
            Self::Text { .. } => "text",
            Self::Image { .. } => "image",
            Self::PushClip { .. } => "clip",
            Self::PopClip => "unclip",
        }
    }
}

/// A canvas that draws nothing and remembers every request, in order.
#[derive(Debug, Default)]
pub struct RecordingCanvas {
    calls: Vec<CanvasCall>,
}

impl RecordingCanvas {
    /// Every request received, in order.
    #[must_use]
    pub fn calls(&self) -> &[CanvasCall] {
        &self.calls
    }

    /// The name of every request received, in order.
    #[must_use]
    pub fn kinds(&self) -> Vec<&'static str> {
        self.calls.iter().map(CanvasCall::kind).collect()
    }
}

impl Canvas for RecordingCanvas {
    fn draw_rect(&mut self, shape: RoundedRect, color: DrawingColor) {
        self.calls.push(CanvasCall::Rect {
            area: area_of(&shape),
            radius: shape.radius().value(),
            color,
        });
    }

    fn draw_border(&mut self, shape: RoundedRect, stroke: BorderStroke) {
        let area = area_of(&shape);
        let radius = shape.radius().value();
        self.calls.push(match stroke.even() {
            Some((color, width)) => CanvasCall::Border {
                area,
                radius,
                width: width.value(),
                color: color.clone(),
            },
            None => CanvasCall::Sides {
                area,
                radius,
                sides: stroke.sides().clone(),
            },
        });
    }

    fn draw_text(&mut self, run: TextRun<'_>, placement: TextPlacement) {
        self.calls.push(CanvasCall::Text {
            text: run.text().to_string(),
            font_family: run.font().family().cloned(),
            font_size: run.font().size(),
            font_weight: run.font().weight(),
            color: run.color().clone(),
            position: placement.origin(),
            alignment: placement.alignment(),
        });
    }

    fn draw_image(&mut self, image: RgbaImage<'_>, placement: ImagePlacement) {
        let area = placement.area();
        let clip = placement.clip();
        self.calls.push(CanvasCall::Image {
            pixel_size: image.size(),
            logical_size: *area.size(),
            position: Position::new(area.x(), area.y()),
            clip: area_of(&clip),
            radius: clip.radius().value(),
        });
    }

    fn push_clip(&mut self, area: Rect) {
        let shape = RoundedRect::new(area, LogicalPx::new(0.0));
        self.calls.push(CanvasCall::PushClip {
            area: area_of(&shape),
        });
    }

    fn pop_clip(&mut self) {
        self.calls.push(CanvasCall::PopClip);
    }
}

/// `[x, y, width, height]` of `shape`, as a [`CanvasCall`] records it.
const fn area_of(shape: &RoundedRect) -> [f32; 4] {
    [
        shape.x().value(),
        shape.y().value(),
        shape.width().value(),
        shape.height().value(),
    ]
}
