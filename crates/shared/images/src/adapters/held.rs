//! Loads what is to be held: files and pixels an app sent, shrunk to the size wanted.
use super::decode::{decode_within, shrunk};
use super::fetch_file::read_file;
use crate::domain::errors::ImageError;
use crate::domain::picture::Picture;
use crate::domain::raw::RawPixels;
use image::{DynamicImage, RgbaImage};
use std::path::Path;

/// The picture in the regular file at `path`, its longer side at most `side`. Blocking.
///
/// # Errors
/// [`ImageError::Read`] when it is not a regular file or cannot be read,
/// [`ImageError::TooLarge`] when it is over 16 MiB, and [`ImageError::Decode`] when it is no
/// picture or one with a side over [`MAX_DECODED_SIDE`](crate::domain::raw::MAX_DECODED_SIDE).
pub fn picture_of_file(path: &Path, side: u32) -> Result<Picture, ImageError> {
    decode_within(&read_file(path)?, side)
}

/// The picture of `pixels`, its longer side at most `side`.
///
/// # Errors
/// [`ImageError::Decode`] when `pixels` are not what they say.
pub fn picture_of_pixels(pixels: &RawPixels, side: u32) -> Result<Picture, ImageError> {
    let checked = pixels.picture()?;
    let extent = checked.size();
    let image = RgbaImage::from_raw(extent.width(), extent.height(), checked.data().to_vec())
        .ok_or_else(|| ImageError::Decode("the pixels do not fill their size".to_owned()))?;
    Ok(shrunk(&DynamicImage::ImageRgba8(image), side))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::raw::Alpha;
    use cranky_primitives::Size;

    #[test]
    fn large_pixels_are_shrunk_keeping_their_ratio() {
        let pixels = RawPixels::new((256, 64, 768), (Alpha::Absent, (8, 3)), &vec![9; 49152]);
        let picture = picture_of_pixels(&pixels, 128).unwrap();
        assert_eq!(picture.size(), Size::new(128, 32));
    }

    #[test]
    fn a_path_that_is_no_file_is_a_read_error() {
        let found = picture_of_file(Path::new("/dev/null"), 128);
        assert!(matches!(found, Err(ImageError::Read { .. })));
    }
}
