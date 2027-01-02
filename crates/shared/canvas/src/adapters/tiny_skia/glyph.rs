//! Shaping text with cosmic-text and compositing its glyphs.
//!
//! The font a run of text is shaped in, as both the canvas and the measurer shape it, and a
//! rasterized glyph placed on the canvas, tinted with the text's paint.
use super::paint::get_family;
use super::weight::face_weight;
use crate::ports::text::{Font, TextFont};
use cosmic_text::{
    Align, Attrs, Buffer, FontSystem, Metrics, PhysicalGlyph, Shaping, SwashImage, Weight,
};
use cranky_config::domain::FontWeight;
use cranky_primitives::geometry::{LogicalPx, Scale};
use tiny_skia::{Mask, Paint, Pixmap, PixmapMut, PixmapPaint, Rect, Transform};

/// A glyph's coverage image and the canvas pixel its top-left corner lands on.
pub(super) struct PlacedGlyph<'image> {
    image: &'image SwashImage,
    x: i32,
    y: i32,
}

impl<'image> PlacedGlyph<'image> {
    /// `image` placed for `glyph`: the glyph's pen position moved by the image's own offset.
    pub(super) const fn new(image: &'image SwashImage, glyph: &PhysicalGlyph) -> Self {
        Self {
            image,
            x: glyph.x.saturating_add(image.placement.left),
            y: glyph.y.saturating_sub(image.placement.top),
        }
    }

    /// Composites the glyph onto `pixmap`, painted with `paint`, which is laid out in canvas
    /// coordinates for the whole text run: it is moved here into the glyph pixmap's own space,
    /// so a gradient reads the same wherever the glyph lands. Only what `mask` leaves is drawn.
    pub(super) fn draw(
        &self,
        pixmap: &mut PixmapMut<'_>,
        (paint, mask): (&Paint<'_>, Option<&Mask>),
    ) {
        let mut local = paint.clone();
        let shift_x = f32::from(i16::try_from(self.x).unwrap_or(0));
        let shift_y = f32::from(i16::try_from(self.y).unwrap_or(0));
        local
            .shader
            .transform(Transform::from_translate(-shift_x, -shift_y));
        if let Some(glyph_pixmap) = self.tinted(&local) {
            pixmap.draw_pixmap(
                self.x,
                self.y,
                glyph_pixmap.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                mask,
            );
        }
    }

    /// The glyph's width and height in pixels (0 when one does not fit a `u16`).
    fn size(&self) -> (f32, f32) {
        let placement = self.image.placement;
        (
            f32::from(u16::try_from(placement.width).unwrap_or(0)),
            f32::from(u16::try_from(placement.height).unwrap_or(0)),
        )
    }

    /// A pixmap of the glyph's size filled with `paint` and masked by its coverage, or `None`
    /// for a glyph without pixels.
    fn tinted(&self, paint: &Paint<'_>) -> Option<Pixmap> {
        let placement = self.image.placement;
        if placement.width == 0 || placement.height == 0 {
            return None;
        }
        let (glyph_w, glyph_h) = self.size();
        let mut glyph_pixmap = Pixmap::new(placement.width, placement.height)?;
        let glyph_rect = Rect::from_xywh(0.0, 0.0, glyph_w, glyph_h)?;
        glyph_pixmap.fill_rect(glyph_rect, paint, Transform::identity(), None);
        apply_glyph_mask(&mut glyph_pixmap, &self.image.data);
        Some(glyph_pixmap)
    }
}

/// Scales every pixel of `glyph_pixmap` (filled with the text's paint) by the coverage `mask`
/// cosmic-text rasterized for the glyph, leaving a premultiplied glyph ready to composite.
fn apply_glyph_mask(glyph_pixmap: &mut Pixmap, mask: &[u8]) {
    for (pixel, &mask_alpha) in glyph_pixmap.pixels_mut().iter_mut().zip(mask.iter()) {
        let scale_channel = |channel: u8| -> u8 {
            let val = u32::from(channel)
                .saturating_mul(u32::from(mask_alpha))
                .checked_div(255)
                .unwrap_or(0);
            u8::try_from(val).unwrap_or(0)
        };
        let alpha = scale_channel(pixel.alpha());
        let red = scale_channel(pixel.red());
        let green = scale_channel(pixel.green());
        let blue = scale_channel(pixel.blue());
        if let Some(premultiplied) =
            tiny_skia::PremultipliedColorU8::from_rgba(red, green, blue, alpha)
        {
            *pixel = premultiplied;
        } else {
            *pixel = tiny_skia::PremultipliedColorU8::TRANSPARENT;
        }
    }
}

/// A text and the width in physical pixels it wraps at, if any.
pub(super) struct ShapingBox<'text> {
    text: &'text str,
    width: Option<f32>,
}

impl<'text> ShapingBox<'text> {
    /// `text` wrapping at `width` physical pixels.
    pub(super) const fn new(text: &'text str, width: Option<f32>) -> Self {
        Self { text, width }
    }

    /// `text` broken only at its own newlines.
    const fn unbounded(text: &'text str) -> Self {
        Self::new(text, None)
    }
}

/// A font family, its weight and its size in physical pixels.
pub(super) struct ShapingFont<'font> {
    family: &'font str,
    physical_size: f32,
    weight: Weight,
}

impl<'font> ShapingFont<'font> {
    /// `font`, each part it leaves unset taken from `default`, sized for `scale`.
    pub(super) fn resolve(font: TextFont<'font>, default: &'font Font, scale: Scale) -> Self {
        let size = font.size().unwrap_or_else(|| default.size()).value();
        let family = font.family().unwrap_or_else(|| default.family()).as_str();
        let weight = font.weight().unwrap_or(FontWeight::NORMAL);
        Self {
            family,
            weight: Weight(weight.value()),
            physical_size: LogicalPx::new(size).apply_scale(scale).value(),
        }
    }

    /// `text` shaped and laid out in this font, with a line height equal to its size.
    pub(super) fn shape(&self, font_system: &mut FontSystem, text: &str) -> Buffer {
        self.shape_within(font_system, &ShapingBox::unbounded(text))
    }

    /// The text of `bounded` shaped in this font, wrapped at its width when it has one: between
    /// words, and between characters for a word wider than the line.
    pub(super) fn shape_within(
        &self,
        font_system: &mut FontSystem,
        bounded: &ShapingBox<'_>,
    ) -> Buffer {
        let metrics = Metrics::new(self.physical_size, self.physical_size * 1.0);
        let mut buffer = Buffer::new(font_system, metrics);
        let family = get_family(self.family);
        let weight = face_weight(font_system.db(), family, self.weight);
        let attrs = Attrs::new().family(family).weight(weight);

        buffer.set_size(bounded.width, None);
        // Lines are aligned by the painter, so a right-to-left one must start at the left too.
        let align = bounded.width.map(|_| Align::Left);
        buffer.set_text(bounded.text, &attrs, Shaping::Advanced, align);
        buffer.shape_until_scroll(font_system, false);
        buffer
    }
}
