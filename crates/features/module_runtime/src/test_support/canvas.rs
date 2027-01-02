//! A canvas factory, canvas and measurer that draw nothing.

use cranky_canvas::ports::canvas::{Canvas, CanvasFactory};
use cranky_canvas::ports::draw::{
    BorderStroke, ImagePlacement, PaintTarget, RgbaImage, RoundedRect,
};
use cranky_canvas::ports::text::Font;
use cranky_canvas::ports::text::TextMeasurer;
use cranky_canvas::ports::text::{TextFont, TextPlacement, TextRun};
use cranky_primitives::geometry::{Rect, Scale, Size};

/// A canvas factory whose canvases draw nothing and whose measurer sizes every text 10 by 10.
#[derive(Debug, Default, Clone)]
pub struct MockCanvasFactory;

impl CanvasFactory for MockCanvasFactory {
    fn create_canvas(&mut self, _target: PaintTarget<'_>, _font: Font) -> impl Canvas + '_ {
        MockCanvas
    }

    fn create_text_measurer(&mut self, _scale: Scale, _font: Font) -> impl TextMeasurer + '_ {
        MockMeasurer
    }
}

/// A canvas that draws nothing.
#[derive(Debug)]
pub struct MockCanvas;

impl Canvas for MockCanvas {
    fn draw_rect(&mut self, _shape: RoundedRect, _color: cranky_primitives::color::DrawingColor) {}

    fn draw_border(&mut self, _shape: RoundedRect, _stroke: BorderStroke) {}

    fn draw_text(&mut self, _run: TextRun<'_>, _placement: TextPlacement) {}

    fn draw_image(&mut self, _image: RgbaImage<'_>, _placement: ImagePlacement) {}

    fn push_clip(&mut self, _area: Rect) {}

    fn pop_clip(&mut self) {}
}

/// A text measurer that reports every text as ten by ten pixels.
#[derive(Debug)]
pub struct MockMeasurer;

impl TextMeasurer for MockMeasurer {
    fn measure(&mut self, _text: &str, _font: TextFont<'_>) -> Size {
        Size::new(10, 10)
    }
}
