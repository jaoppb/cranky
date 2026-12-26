//! SVG documents, rasterised into straight RGBA without reading anything outside themselves.

use crate::domain::cache::MAX_SIDE;
use crate::domain::errors::ImageError;
use crate::domain::picture::Picture;
use cranky_primitives::numeric::f32_to_u32;
use cranky_primitives::{BinaryData, Size};
use resvg::{tiny_skia, usvg};
use std::sync::{Arc, OnceLock};

/// What a document with text holds: an element, or a nested document that may have one.
const TEXT_MARKS: [&[u8]; 3] = [b"<text", b":text", b"data:image/svg"];

/// Whether `bytes` are markup, which no bitmap format starts with, so they are read as SVG.
pub(super) fn is_markup(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    bytes.trim_ascii_start().starts_with(b"<")
}

/// The document `bytes` hold, drawn with its longer side [`MAX_SIDE`] pixels long, keeping its
/// proportions.
pub(super) fn rasterize(bytes: &[u8]) -> Result<Picture, ImageError> {
    let tree = parse(bytes)?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let scale = side_as_f32(MAX_SIDE) / width.max(height);
    let fitted = |length: f32| f32_to_u32((length * scale).round()).clamp(1, MAX_SIDE);
    let size = Size::new(fitted(width), fitted(height));
    render(&tree, size, tiny_skia::Transform::from_scale(scale, scale))
}

/// The document `bytes` hold, drawn as large as fits a square of `side` pixels and centred in
/// it.
///
/// # Errors
/// [`ImageError::Decode`] when they are not an SVG document or `side` cannot be drawn.
pub fn rasterize_square(bytes: &[u8], side: u32) -> Result<Picture, ImageError> {
    let tree = parse(bytes)?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let target = side_as_f32(side);
    let scale = (target / width).min(target / height).max(0.001);
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(
        width.mul_add(-scale, target) / 2.0,
        height.mul_add(-scale, target) / 2.0,
    );
    render(&tree, Size::new(side, side), transform)
}

fn side_as_f32(side: u32) -> f32 {
    f32::from(u16::try_from(side).unwrap_or(u16::MAX))
}

/// Parses `bytes`, ignoring every reference to a file or a URL.
fn parse(bytes: &[u8]) -> Result<usvg::Tree, ImageError> {
    let mut options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    if may_have_text(bytes) {
        options.fontdb = system_fonts();
    }
    parse_with(bytes, &options)
}

fn parse_with(bytes: &[u8], options: &usvg::Options<'_>) -> Result<usvg::Tree, ImageError> {
    let text = std::str::from_utf8(bytes).map_err(|error| ImageError::Decode(error.to_string()))?;
    usvg::Tree::from_str(text, options).map_err(|error| ImageError::Decode(error.to_string()))
}

fn may_have_text(bytes: &[u8]) -> bool {
    TEXT_MARKS
        .iter()
        .any(|mark| bytes.windows(mark.len()).any(|window| window == *mark))
}

/// The system's fonts, scanned by the first document that needs them.
fn system_fonts() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    Arc::clone(FONTS.get_or_init(|| {
        let mut database = usvg::fontdb::Database::new();
        database.load_system_fonts();
        Arc::new(database)
    }))
}

/// `tree` drawn through `transform` on a transparent picture of `size`.
fn render(
    tree: &usvg::Tree,
    size: Size,
    transform: tiny_skia::Transform,
) -> Result<Picture, ImageError> {
    let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height())
        .ok_or_else(|| ImageError::Decode("the SVG cannot be drawn at this size".to_owned()))?;
    resvg::render(tree, transform, &mut pixmap.as_mut());
    let straight: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect();
    Ok(Picture::new(BinaryData::new(straight), size))
}

#[cfg(test)]
mod tests;
