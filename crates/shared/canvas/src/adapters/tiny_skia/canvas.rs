//! The canvas that paints into a borrowed pixel buffer with tiny-skia and cosmic-text.
//!
//! With the font cache it paints with, and the factory that builds a canvas over it.
use super::clip::ClipStack;
use super::measurer::CosmicTextMeasurer;
use crate::ports::canvas::{Canvas, CanvasFactory};
use crate::ports::draw::{BorderStroke, ImagePlacement, PaintTarget, RgbaImage, RoundedRect};
use crate::ports::text::{Font, TextPlacement, TextRun};
use cosmic_text::fontdb::Database;
use cosmic_text::{FontSystem, SwashCache};
use cranky_primitives::color::DrawingColor;
use cranky_primitives::geometry::{Rect, Scale};
use std::path::{Path, PathBuf};
use tiny_skia::PixmapMut;

/// The family of the built-in default font, which a factory made from a font directory draws
/// generic monospace text with.
pub const PINNED_FONT_FAMILY: &str = "MartianMono Nerd Font Mono";

/// The locale a factory made from a font directory shapes text for, whatever the machine's is.
const PINNED_LOCALE: &str = "en-US";

/// Why a factory could not be made from a font directory.
#[derive(Debug, thiserror::Error)]
pub enum FontDirError {
    /// The directory is missing, unreadable or holds no face of [`PINNED_FONT_FAMILY`].
    #[error("no face of {PINNED_FONT_FAMILY} in the font directory {}", directory.display())]
    MissingPinnedFont {
        /// The directory that was read.
        directory: PathBuf,
    },
}

pub(crate) struct TinySkiaCosmicCanvas<'a> {
    pub(crate) pixmap: Option<PixmapMut<'a>>,
    pub(super) fonts: &'a mut FontCache,
    pub(crate) scale: Scale,
    pub(crate) default_font: Font,
    pub(super) clips: ClipStack,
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
            clips: ClipStack::default(),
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

    fn draw_image(&mut self, image: RgbaImage<'_>, placement: ImagePlacement) {
        self.draw_image_impl(image, placement);
    }

    fn push_clip(&mut self, area: Rect) {
        let Some(pixmap) = &self.pixmap else {
            return;
        };
        let surface = (pixmap.width(), pixmap.height());
        self.clips.push((area, self.scale), surface);
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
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

    /// A font system over the fonts of `directory` and its subdirectories alone, with generic
    /// monospace set to [`PINNED_FONT_FAMILY`].
    fn from_dir(directory: &Path) -> Result<Self, FontDirError> {
        let mut database = Database::new();
        database.load_fonts_dir(directory);
        let pinned = database.faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name == PINNED_FONT_FAMILY)
        });
        if !pinned {
            return Err(FontDirError::MissingPinnedFont {
                directory: directory.to_path_buf(),
            });
        }
        database.set_monospace_family(PINNED_FONT_FAMILY);
        Ok(Self::over(PINNED_LOCALE.to_string(), database))
    }

    fn over(locale: String, database: Database) -> Self {
        Self {
            font_system: FontSystem::new_with_locale_and_db(locale, database),
            swash_cache: SwashCache::new(),
        }
    }

    /// A cache over the same fonts and locale, with an empty glyph cache.
    fn same_fonts(&self) -> Self {
        Self::over(
            self.font_system.locale().to_string(),
            self.font_system.db().clone(),
        )
    }
}

/// Makes the canvases and text measurers a render pipeline paints with, all sharing its one font
/// system and glyph cache.
///
/// A clone has the same fonts in a font system and cache of its own.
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
        Self {
            fonts: self.fonts.same_fonts(),
        }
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

    /// A factory that draws with the fonts in `directory` and its subdirectories alone, none
    /// of the system's, for output that does not depend on the machine.
    ///
    /// Generic monospace text is set in [`PINNED_FONT_FAMILY`] and text is shaped for the
    /// `en-US` locale.
    ///
    /// # Errors
    ///
    /// Returns [`FontDirError`] when the directory holds no face of [`PINNED_FONT_FAMILY`].
    pub fn from_font_dir(directory: &Path) -> Result<Self, FontDirError> {
        FontCache::from_dir(directory).map(|fonts| Self { fonts })
    }
}

#[cfg(test)]
impl TinySkiaCanvasFactory {
    pub(super) const fn fonts(&self) -> &FontCache {
        &self.fonts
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
    ) -> impl crate::ports::text::TextMeasurer + '_ {
        CosmicTextMeasurer::new(&mut self.fonts.font_system, scale, font)
    }
}
