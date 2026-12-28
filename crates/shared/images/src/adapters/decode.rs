use super::svg;
use crate::domain::errors::ImageError;
use crate::domain::picture::Picture;
use crate::domain::raw::MAX_DECODED_SIDE;
use cranky_primitives::{BinaryData, Size};
use image::imageops::FilterType;
use image::{DynamicImage, ImageReader, Limits};
use std::io::Cursor;

/// The most memory, in bytes, a decoder may allocate: far above any real cover, far below a
/// decompression bomb.
const MAX_ALLOC: u64 = 256 * 1024 * 1024;

/// The picture `bytes` hold, as straight RGBA with its longer side at most `max_side`; an SVG
/// document is drawn with its longer side exactly that long.
pub(super) fn decode(bytes: &[u8], max_side: u32) -> Result<Picture, ImageError> {
    if svg::is_markup(bytes) {
        return svg::rasterize(bytes, max_side);
    }
    let decoded = read_bitmap(bytes)?;
    Ok(picture_of(
        &if decoded.width().max(decoded.height()) > max_side {
            decoded.resize(max_side, max_side, FilterType::Triangle)
        } else {
            decoded
        },
    ))
}

/// The picture `bytes` hold with its longer side exactly `side` long, enlarged if need be.
pub(super) fn decode_to_side(bytes: &[u8], side: u32) -> Result<Picture, ImageError> {
    if svg::is_markup(bytes) {
        return svg::rasterize(bytes, side);
    }
    Ok(picture_of(&read_bitmap(bytes)?.resize(
        side,
        side,
        FilterType::Lanczos3,
    )))
}

/// The picture `bytes` hold with its longer side at most `side` long, never enlarged; a bitmap
/// with a side over [`MAX_DECODED_SIDE`] is refused before it is decoded.
pub(super) fn decode_within(bytes: &[u8], side: u32) -> Result<Picture, ImageError> {
    if svg::is_markup(bytes) {
        return svg::rasterize(bytes, side);
    }
    let mut limits = limits();
    limits.max_image_width = Some(MAX_DECODED_SIDE);
    limits.max_image_height = Some(MAX_DECODED_SIDE);
    Ok(shrunk(&read_limited(bytes, limits)?, side))
}

/// `image` with its longer side at most `side` long.
pub(super) fn shrunk(image: &DynamicImage, side: u32) -> Picture {
    if image.width().max(image.height()) > side {
        picture_of(&image.resize(side, side, FilterType::Lanczos3))
    } else {
        picture_of(image)
    }
}

/// The bitmap `bytes` hold, decoded within [`MAX_ALLOC`].
fn read_bitmap(bytes: &[u8]) -> Result<DynamicImage, ImageError> {
    read_limited(bytes, limits())
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    limits
}

fn read_limited(bytes: &[u8], limits: Limits) -> Result<DynamicImage, ImageError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| ImageError::Decode(error.to_string()))?;
    reader.limits(limits);
    reader
        .decode()
        .map_err(|error| ImageError::Decode(error.to_string()))
}

fn picture_of(image: &DynamicImage) -> Picture {
    let buffer = image.to_rgba8();
    let size = Size::new(buffer.width(), buffer.height());
    Picture::new(BinaryData::new(buffer.into_raw()), size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let image = RgbaImage::from_pixel(width, height, Rgba([200, 100, 50, 255]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, format)
            .unwrap();
        bytes.into_inner()
    }

    #[test]
    fn a_png_decodes_to_straight_rgba() {
        let picture = decode(&encoded(4, 2, ImageFormat::Png), 512).unwrap();
        assert_eq!(picture.size(), Size::new(4, 2));
        assert_eq!(picture.data().len(), 4 * 2 * 4);
        assert_eq!(
            picture.data().as_slice().get(..4),
            Some(&[200, 100, 50, 255][..])
        );
    }

    #[test]
    fn a_jpeg_decodes_to_the_right_size_and_colour() {
        let picture = decode(&encoded(8, 8, ImageFormat::Jpeg), 512).unwrap();
        assert_eq!(picture.size(), Size::new(8, 8));
        let pixel = picture.data().as_slice().get(..4).unwrap();
        assert!(pixel.first().is_some_and(|red| red.abs_diff(200) < 10));
        assert_eq!(pixel.get(3), Some(&255));
    }

    #[test]
    fn a_large_picture_is_downscaled_keeping_its_ratio() {
        let picture = decode(&encoded(1024, 256, ImageFormat::Png), 512).unwrap();
        assert_eq!(picture.size(), Size::new(512, 128));
        assert_eq!(picture.data().len(), 512 * 128 * 4);
    }

    #[test]
    fn the_side_given_is_the_one_a_picture_is_shrunk_to() {
        let picture = decode(&encoded(1024, 256, ImageFormat::Png), 1024).unwrap();
        assert_eq!(picture.size(), Size::new(1024, 256));
        let picture = decode(&encoded(1024, 256, ImageFormat::Png), 128).unwrap();
        assert_eq!(picture.size(), Size::new(128, 32));
    }

    #[test]
    fn markup_is_drawn_as_svg_whatever_the_source_is_called() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#;
        assert_eq!(decode(svg, 512).unwrap().size(), Size::new(512, 512));
    }

    #[test]
    fn a_held_picture_is_shrunk_and_never_enlarged() {
        let side = |bytes: &[u8]| decode_within(bytes, 128).unwrap().size();
        assert_eq!(
            side(&encoded(512, 256, ImageFormat::Png)),
            Size::new(128, 64)
        );
        assert_eq!(side(&encoded(16, 8, ImageFormat::Png)), Size::new(16, 8));
    }

    #[test]
    fn a_picture_that_decodes_too_large_is_refused() {
        let wide = encoded(MAX_DECODED_SIDE + 1, 1, ImageFormat::Png);
        assert!(matches!(
            decode_within(&wide, 128),
            Err(ImageError::Decode(_))
        ));
        let widest = encoded(MAX_DECODED_SIDE, 1, ImageFormat::Png);
        assert!(decode_within(&widest, 128).is_ok());
    }

    #[test]
    fn garbage_is_a_decode_error() {
        assert!(matches!(
            decode(b"not a picture", 512),
            Err(ImageError::Decode(_))
        ));
    }
}
