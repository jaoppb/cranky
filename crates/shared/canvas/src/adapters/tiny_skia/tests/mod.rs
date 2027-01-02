mod canvas;
mod clip;
mod font_dir;
mod fonts;
mod glyphs;
mod measure;
mod pixels;
mod placement;
mod sides;
mod text;
mod weight;
mod wrap;

use crate::ports::draw::PaintTarget;
use cranky_primitives::geometry::{Scale, Size};

/// A target over all of `pixmap`, drawn into at `scale`.
fn target(pixmap: &mut tiny_skia::Pixmap, scale: f32) -> PaintTarget<'_> {
    let size = Size::new(pixmap.width(), pixmap.height());
    PaintTarget::new(pixmap.data_mut(), size, Scale::new(scale))
}

/// A canvas over all of `pixmap` at scale 1, with a 14px sans-serif default font.
fn sans_canvas<'a>(
    pixmap: &'a mut tiny_skia::Pixmap,
    fonts: &'a mut super::canvas::FontCache,
) -> super::canvas::TinySkiaCosmicCanvas<'a> {
    use cranky_config::domain::{FontFamily, FontSize};
    let font = crate::ports::text::Font::new(
        FontFamily::new("sans-serif".to_string()),
        FontSize::new(14.0),
    );
    super::canvas::TinySkiaCosmicCanvas::new(target(pixmap, 1.0), fonts, font)
}
