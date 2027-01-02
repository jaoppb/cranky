//! Drawing on the tiny-skia canvas: rounded rectangles with their borders, text runs and images.
use super::canvas::{FontCache, TinySkiaCosmicCanvas};
use super::glyph::{PlacedGlyph, ShapingFont};
use super::halve::halve_towards;
use super::paint::get_paint;
use super::physical_box::PhysicalBox;
use super::wrap::Wrapper;
use crate::ports::draw::{BorderStroke, ImagePlacement, RgbaImage, RoundedRect};
use crate::ports::text::{TextPlacement, TextRun};
use cosmic_text::{Buffer, PhysicalGlyph, SwashContent};
use cranky_primitives::color::DrawingColor;
use cranky_primitives::geometry::{LogicalPx, Rect as LogicalRect, Scale, Size};
use tiny_skia::{FillRule, LineCap, LineJoin, Mask, PathBuilder, Rect, Stroke, Transform};

impl TinySkiaCosmicCanvas<'_> {
    pub(crate) fn draw_rect_impl(&mut self, shape: RoundedRect, color: &DrawingColor) {
        let Some(pixmap) = &mut self.pixmap else {
            return;
        };
        let Some(physical_rect) = scaled_rect(&shape, self.scale) else {
            return;
        };
        let paint = get_paint(color, physical_rect);
        let radius = corner_radius(&shape, physical_rect, self.scale);
        let mask = self.clips.mask();

        if radius <= 0.0 {
            pixmap.fill_rect(physical_rect, &paint, Transform::identity(), mask);
        } else if let Some(path) = PhysicalBox::covering(physical_rect).rounded_path(radius) {
            pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                mask,
            );
        }
    }

    pub(crate) fn draw_border_impl(&mut self, shape: RoundedRect, border: &BorderStroke) {
        match border.even() {
            Some((color, width)) => self.draw_even_border(shape, (color, width)),
            None => self.draw_sides(shape, border),
        }
    }

    fn draw_even_border(&mut self, shape: RoundedRect, (color, width): (&DrawingColor, LogicalPx)) {
        let Some(pixmap) = &mut self.pixmap else {
            return;
        };
        let stroke_w = width.apply_scale(self.scale).value();
        if stroke_w <= 0.0 {
            return;
        }
        let Some(physical_rect) = scaled_rect(&shape, self.scale) else {
            return;
        };
        let paint = get_paint(color, physical_rect);

        let half_stroke = stroke_w / 2.0;
        let bounds = PhysicalBox::inside_stroke(physical_rect, stroke_w);
        let clamped_radius = (shape.radius().apply_scale(self.scale).value() - half_stroke)
            .clamp(0.0, bounds.max_radius());

        let path = if clamped_radius <= 0.0 {
            bounds.square_path()
        } else {
            bounds.rounded_path(clamped_radius)
        };
        if let Some(path) = path {
            let stroke = border_stroke(stroke_w);
            let mask = self.clips.mask();
            pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), mask);
        }
    }
}

/// The corner radius of `shape` in physical pixels, as far as `physical` holds it.
fn corner_radius(shape: &RoundedRect, physical: Rect, scale: Scale) -> f32 {
    shape
        .radius()
        .apply_scale(scale)
        .value()
        .min(physical.width() / 2.0)
        .min(physical.height() / 2.0)
}

/// The rectangle of `shape` in physical pixels at `scale`, or `None` when it is not a valid one.
pub(super) fn scaled_rect(shape: &RoundedRect, scale: Scale) -> Option<Rect> {
    let physical_x = shape.x().apply_scale(scale).value();
    let physical_y = shape.y().apply_scale(scale).value();
    let physical_w = shape.width().apply_scale(scale).value();
    let physical_h = shape.height().apply_scale(scale).value();
    Rect::from_xywh(physical_x, physical_y, physical_w, physical_h)
}

/// The mask that keeps an image inside its clip, in physical pixels of a `surface` of
/// (width, height); `None` when the image needs none: the clip has square corners and holds the
/// whole area.
fn clip_mask(placement: &ImagePlacement, scale: Scale, surface: (u32, u32)) -> Option<Mask> {
    let clip = placement.clip();
    if clip.radius().value() <= 0.0 && !clip.is_exceeded_by(&placement.area()) {
        return None;
    }
    let physical = scaled_rect(&clip, scale)?;
    let radius = clip
        .radius()
        .apply_scale(scale)
        .value()
        .clamp(0.0, physical.width().min(physical.height()) / 2.0);
    let path = if radius > 0.0 {
        PhysicalBox::covering(physical).rounded_path(radius)?
    } else {
        PathBuilder::from_rect(physical)
    };
    let mut mask = Mask::new(surface.0, surface.1)?;
    mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
    Some(mask)
}

/// A solid stroke `width` pixels wide with butt caps and mitred joins.
const fn border_stroke(width: f32) -> Stroke {
    Stroke {
        width,
        miter_limit: 4.0,
        line_cap: LineCap::Butt,
        line_join: LineJoin::Miter,
        dash: None,
    }
}

impl TinySkiaCosmicCanvas<'_> {
    pub(crate) fn draw_text_impl(&mut self, run: &TextRun<'_>, placement: TextPlacement) {
        let Some(pixmap) = &mut self.pixmap else {
            return;
        };
        let font = ShapingFont::resolve(run.font(), &self.default_font, self.scale);
        let width = placement.alignment().available_width();
        let buffer = match run.wrap() {
            Some(limit) => Wrapper::new(&font, &mut self.fonts.font_system)
                .within(Some(width), self.scale)
                .shape(run.text(), limit),
            None => font.shape(&mut self.fonts.font_system, run.text()),
        };
        let lines = LinePlacement::new(run, placement, self.scale).over(&buffer);
        let physical_y = scaled_coordinate(placement.origin().y(), self.scale);

        let glyphs = placed_glyphs(&buffer, lines, physical_y);
        let Some(run_box) = run_box(&buffer, lines, physical_y) else {
            return;
        };
        let paint = get_paint(run.color(), run_box);
        let ink = (&paint, self.clips.mask());
        for_each_mask_glyph(self.fonts, glyphs, |glyph| glyph.draw(pixmap, ink));
    }

    pub(crate) fn draw_image_impl(&mut self, image: RgbaImage<'_>, placement: ImagePlacement) {
        let scale = self.scale;
        let Some(pixmap) = &mut self.pixmap else {
            return;
        };
        let area = placement.area();
        let target = (
            scaled_length(area.width(), scale),
            scaled_length(area.height(), scale),
        );
        let (bgra_premul, size) =
            halve_towards(premultiplied_bgra(image.data()), image.size(), target);

        if let Some(image_pixmap) =
            tiny_skia::PixmapRef::from_bytes(&bgra_premul, size.width(), size.height())
        {
            let paint = tiny_skia::PixmapPaint {
                quality: tiny_skia::FilterQuality::Bilinear,
                ..tiny_skia::PixmapPaint::default()
            };
            let transform = image_transform(area, size, scale);
            let own = clip_mask(&placement, scale, (pixmap.width(), pixmap.height()));
            let own = self.clips.narrowed(own);
            let mask = own.as_ref().or_else(|| self.clips.mask());
            pixmap.draw_pixmap(0, 0, image_pixmap, &paint, transform, mask);
        }
    }
}

/// The glyphs of `buffer` in physical pixels, its lines placed as `lines` says from `top` down.
fn placed_glyphs(
    buffer: &Buffer,
    lines: LinePlacement,
    top: f32,
) -> impl Iterator<Item = PhysicalGlyph> {
    buffer.layout_runs().flat_map(move |line| {
        let left = lines.left_of(line.line_w);
        line.glyphs
            .iter()
            .map(move |glyph| glyph.physical((left, top + line.line_y), 1.0))
    })
}

/// The box the lines of `buffer` fill, placed as `lines` says from `top` down, which a text
/// gradient spans; `None` when the text has no lines or the box is not finite.
fn run_box(buffer: &Buffer, lines: LinePlacement, top: f32) -> Option<Rect> {
    let (left, right, bottom) = buffer.layout_runs().fold(
        (f32::INFINITY, f32::NEG_INFINITY, 0.0_f32),
        |(left, right, low), line| {
            let start = lines.left_of(line.line_w);
            (
                left.min(start),
                right.max(start + line.line_w),
                low.max(line.line_top + line.line_height),
            )
        },
    );
    Rect::from_xywh(left, top, right - left, bottom)
}

/// Hands `draw` each of `glyphs` that `fonts` rasterizes to a coverage mask, placed for the
/// glyph; a glyph with no image or a color image is skipped.
fn for_each_mask_glyph(
    fonts: &mut FontCache,
    glyphs: impl Iterator<Item = PhysicalGlyph>,
    mut draw: impl FnMut(&PlacedGlyph<'_>),
) {
    for glyph in glyphs {
        if let Some(image) = fonts
            .swash_cache
            .get_image(&mut fonts.font_system, glyph.cache_key)
            && image.content == SwashContent::Mask
        {
            draw(&PlacedGlyph::new(image, &glyph));
        }
    }
}

/// Where each line of a text starts, in physical pixels: the placement's origin, moved right as
/// its alignment asks within the width it has. A wrapping text aligns every line on its own;
/// any other moves as one block, by its widest line.
#[derive(Clone, Copy)]
struct LinePlacement {
    placement: TextPlacement,
    scale: Scale,
    alignment: LineAlignment,
}

/// What a line is aligned by.
#[derive(Clone, Copy)]
enum LineAlignment {
    /// Its own width.
    Each,
    /// The width of the widest line of its text.
    Block(f32),
}

impl LinePlacement {
    const fn new(run: &TextRun<'_>, placement: TextPlacement, scale: Scale) -> Self {
        let alignment = match run.wrap() {
            Some(_) => LineAlignment::Each,
            None => LineAlignment::Block(0.0),
        };
        Self {
            placement,
            scale,
            alignment,
        }
    }

    /// This placement for the lines of `buffer`.
    fn over(mut self, buffer: &Buffer) -> Self {
        if matches!(self.alignment, LineAlignment::Block(_)) {
            let widest = buffer
                .layout_runs()
                .fold(0.0_f32, |widest, run| widest.max(run.line_w));
            self.alignment = LineAlignment::Block(widest);
        }
        self
    }

    /// The left edge of a line `line_width` physical pixels wide.
    fn left_of(self, line_width: f32) -> f32 {
        let alignment = self.placement.alignment();
        let origin_x = scaled_coordinate(self.placement.origin().x(), self.scale);
        let width = match self.alignment {
            LineAlignment::Each => line_width,
            LineAlignment::Block(widest) => widest,
        };
        origin_x
            + alignment.align().offset(
                scaled_length(alignment.available_width(), self.scale),
                width,
            )
    }
}

/// A logical `coordinate` (0 when it does not fit an `i16`) in physical pixels at `scale`.
pub(super) fn scaled_coordinate(coordinate: i32, scale: Scale) -> f32 {
    let logical = f32::from(i16::try_from(coordinate).unwrap_or(0));
    LogicalPx::new(logical).apply_scale(scale).value()
}

/// A logical `length` (0 when it does not fit a `u16`) in physical pixels at `scale`.
pub(super) fn scaled_length(length: u32, scale: Scale) -> f32 {
    let logical = f32::from(u16::try_from(length).unwrap_or(0));
    LogicalPx::new(logical).apply_scale(scale).value()
}

/// The RGBA `pixels` as premultiplied BGRA, the layout tiny-skia composites.
fn premultiplied_bgra(pixels: &[u8]) -> Vec<u8> {
    let mut bgra_premul = Vec::with_capacity(pixels.len());
    for &[red, green, blue, alpha] in pixels.as_chunks::<4>().0 {
        let premul = |channel: u8| -> u8 {
            let val = u32::from(channel)
                .saturating_mul(u32::from(alpha))
                .checked_div(255)
                .unwrap_or(0);
            u8::try_from(val).unwrap_or(0)
        };

        let r_p = premul(red);
        let g_p = premul(green);
        let b_p = premul(blue);

        bgra_premul.push(b_p);
        bgra_premul.push(g_p);
        bgra_premul.push(r_p);
        bgra_premul.push(alpha);
    }
    bgra_premul
}

/// Stretches an image of `size` pixels over `area`, in physical pixels at `scale`.
fn image_transform(area: LogicalRect, size: Size, scale: Scale) -> Transform {
    let physical_w = scaled_length(area.width(), scale);
    let physical_h = scaled_length(area.height(), scale);

    let px_w = f32::from(u16::try_from(size.width()).unwrap_or(1));
    let px_h = f32::from(u16::try_from(size.height()).unwrap_or(1));
    let scale_x = physical_w / px_w;
    let scale_y = physical_h / px_h;

    let physical_x = scaled_coordinate(area.x(), scale);
    let physical_y = scaled_coordinate(area.y(), scale);

    Transform::from_scale(scale_x, scale_y).post_translate(physical_x, physical_y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::text::Font;
    use crate::ports::text::TextFont;
    use cosmic_text::{CacheKey, CacheKeyFlags, Weight, fontdb};
    use cranky_config::domain::{FontFamily, FontSize};

    /// How many of `glyphs` `for_each_mask_glyph` hands on to be drawn.
    fn drawn_count(fonts: &mut FontCache, glyphs: Vec<PhysicalGlyph>) -> usize {
        let mut count = 0_usize;
        for_each_mask_glyph(fonts, glyphs.into_iter(), |_| {
            count = count.saturating_add(1);
        });
        count
    }

    /// The glyphs of `text` shaped in 14px sans-serif, placed at the origin.
    fn shaped_glyphs(fonts: &mut FontCache, text: &str) -> Vec<PhysicalGlyph> {
        let font = Font::new(
            FontFamily::new("sans-serif".to_string()),
            FontSize::new(14.0),
        );
        let shaping = ShapingFont::resolve(TextFont::default(), &font, Scale::new(1.0));
        let buffer = shaping.shape(&mut fonts.font_system, text);
        buffer
            .layout_runs()
            .flat_map(|line| {
                line.glyphs
                    .iter()
                    .map(|glyph| glyph.physical((0.0, 0.0), 1.0))
            })
            .collect()
    }

    #[test]
    fn a_glyph_of_a_font_the_system_lacks_is_skipped() {
        let mut fonts = FontCache::new();
        let (cache_key, _, _) = CacheKey::new(
            fontdb::ID::dummy(),
            1,
            14.0,
            (0.0, 0.0),
            Weight::NORMAL,
            CacheKeyFlags::empty(),
        );
        let missing = PhysicalGlyph {
            cache_key,
            x: 0,
            y: 0,
        };

        assert_eq!(drawn_count(&mut fonts, vec![missing]), 0);
    }

    #[test]
    fn each_glyph_rasterized_to_a_mask_is_drawn_once() {
        let mut fonts = FontCache::new();
        let glyphs = shaped_glyphs(&mut fonts, "MW");

        assert_eq!(glyphs.len(), 2);
        assert_eq!(drawn_count(&mut fonts, glyphs), 2);
    }
}
