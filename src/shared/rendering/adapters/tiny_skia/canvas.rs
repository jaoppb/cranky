//! The canvas that paints into a borrowed pixel buffer with tiny-skia and cosmic-text.
//!
//! With the font cache it paints with, and the factory that builds a canvas over it.
use super::measurer::CosmicTextMeasurer;
use crate::shared::primitives::color::DrawingColor;
use crate::shared::primitives::geometry::{Rect, Scale};
use crate::shared::rendering::ports::canvas::{Canvas, CanvasFactory};
use crate::shared::rendering::ports::draw::{BorderStroke, PaintTarget, RgbaImage, RoundedRect};
use crate::shared::rendering::ports::text::{Font, TextPlacement, TextRun};
use cosmic_text::{FontSystem, SwashCache};
use tiny_skia::PixmapMut;

pub(crate) struct TinySkiaCosmicCanvas<'a> {
    pub(crate) pixmap: Option<PixmapMut<'a>>,
    pub(super) fonts: &'a mut FontCache,
    pub(crate) scale: Scale,
    pub(crate) default_font: Font,
}

impl<'a> TinySkiaCosmicCanvas<'a> {
    /// A canvas over `target`, shaping text with `fonts` and `default_font`; it draws nothing
    /// when `target`'s buffer does not hold its size.
    #[must_use]
    pub(super) fn new(
        target: PaintTarget<'a>,
        fonts: &'a mut FontCache,
        default_font: Font,
    ) -> Self {
        let size = target.size();
        let scale = target.scale();
        let pixmap = PixmapMut::from_bytes(target.into_pixels(), size.width(), size.height());
        Self {
            pixmap,
            fonts,
            scale,
            default_font,
        }
    }
}

impl Canvas for TinySkiaCosmicCanvas<'_> {
    fn draw_rect(&mut self, shape: RoundedRect, color: DrawingColor) {
        self.draw_rect_impl(shape, &color);
    }

    fn draw_border(&mut self, shape: RoundedRect, stroke: BorderStroke) {
        self.draw_border_impl(shape, &stroke);
    }

    fn draw_text(&mut self, run: TextRun<'_>, placement: TextPlacement) {
        self.draw_text_impl(&run, placement);
    }

    fn draw_image(&mut self, image: RgbaImage<'_>, area: Rect) {
        self.draw_image_impl(image, area);
    }
}

/// The font system text is shaped with and the cache its glyphs are rasterised into, which the
/// canvases of one factory share.
#[derive(Debug)]
pub(super) struct FontCache {
    pub(super) font_system: FontSystem,
    pub(super) swash_cache: SwashCache,
}

impl FontCache {
    /// Loads the system fonts into a new font system, with an empty glyph cache.
    #[must_use]
    pub(super) fn new() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
        }
    }
}

/// Makes the canvases and text measurers a render pipeline paints with, all sharing its one font
/// system and glyph cache.
///
/// A clone loads its own font system and cache rather than sharing them.
#[derive(Debug)]
pub struct TinySkiaCanvasFactory {
    fonts: FontCache,
}

impl Default for TinySkiaCanvasFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for TinySkiaCanvasFactory {
    fn clone(&self) -> Self {
        Self::new()
    }
}

impl TinySkiaCanvasFactory {
    /// Loads the system fonts into a new font system, with an empty glyph cache.
    #[must_use]
    pub fn new() -> Self {
        Self {
            fonts: FontCache::new(),
        }
    }
}

impl CanvasFactory for TinySkiaCanvasFactory {
    fn create_canvas<'a>(&'a mut self, target: PaintTarget<'a>, font: Font) -> impl Canvas + 'a {
        TinySkiaCosmicCanvas::new(target, &mut self.fonts, font)
    }

    fn create_text_measurer(
        &mut self,
        scale: Scale,
        font: Font,
    ) -> impl crate::features::layout_engine::domain::TextMeasurer + '_ {
        CosmicTextMeasurer::new(&mut self.fonts.font_system, scale, font)
    }
}
