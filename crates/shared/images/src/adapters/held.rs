//! Loads what is to be held: files and pixels an app sent, shrunk to the size wanted.
use super::decode::{decode_within, shrunk};
use super::fetch_file::read_file;
use crate::domain::errors::ImageError;
use crate::domain::limits::{ImageLimits, SharedLimits};
use crate::domain::picture::Picture;
use crate::domain::raw::RawPixels;
use image::{DynamicImage, RgbaImage};
use std::path::Path;

/// The picture in the regular file at `path`, its longer side at most `side`. Blocking.
///
/// # Errors
/// [`ImageError::Read`] when it is not a regular file or cannot be read,
/// [`ImageError::TooLarge`] when it is over the `[images]` byte limit, and [`ImageError::Decode`] when it is no
/// picture or one with a side over [`MAX_DECODED_SIDE`](crate::domain::raw::MAX_DECODED_SIDE).
pub fn picture_of_file(path: &Path, side: u32) -> Result<Picture, ImageError> {
    file_within(path, side, SharedLimits::process().get())
}

fn file_within(path: &Path, side: u32, limits: ImageLimits) -> Result<Picture, ImageError> {
    let bytes = read_file(path, limits.max_source_bytes())?;
    decode_within(&bytes, side.min(limits.max_side()))
}

/// The picture the encoded `bytes` hold, its longer side at most `side`. Blocking.
///
/// # Errors
/// [`ImageError::Decode`] when they are no picture or one with a side over
/// [`MAX_DECODED_SIDE`](crate::domain::raw::MAX_DECODED_SIDE).
pub fn picture_of_bytes(bytes: &[u8], side: u32) -> Result<Picture, ImageError> {
    decode_within(bytes, side.min(SharedLimits::process().get().max_side()))
}

/// The picture of `pixels`, its longer side at most `side`.
///
/// # Errors
/// [`ImageError::TooLarge`] when they are over the `[images]` byte limit, and
/// [`ImageError::Decode`] when `pixels` are not what they say.
pub fn picture_of_pixels(pixels: &RawPixels, side: u32) -> Result<Picture, ImageError> {
    pixels_within(pixels, side, SharedLimits::process().get())
}

fn pixels_within(
    pixels: &RawPixels,
    side: u32,
    limits: ImageLimits,
) -> Result<Picture, ImageError> {
    let limit = limits.max_source_bytes();
    if !u64::try_from(pixels.len()).is_ok_and(|length| length <= limit) {
        return Err(ImageError::TooLarge { limit });
    }
    let checked = pixels.picture()?;
    let extent = checked.size();
    let image = RgbaImage::from_raw(extent.width(), extent.height(), checked.data().to_vec())
        .ok_or_else(|| ImageError::Decode("the pixels do not fill their size".to_owned()))?;
    Ok(shrunk(
        &DynamicImage::ImageRgba8(image),
        side.min(limits.max_side()),
    ))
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
    fn the_limits_bound_the_bytes_and_the_side() {
        let pixels = RawPixels::new((256, 64, 768), (Alpha::Absent, (8, 3)), &vec![9; 49152]);
        let tight = ImageLimits::new(64, 49152, 8);
        let picture = pixels_within(&pixels, 128, tight).unwrap();
        assert_eq!(picture.size(), Size::new(64, 16));
        let refused = pixels_within(&pixels, 128, ImageLimits::new(64, 49151, 8));
        assert!(matches!(
            refused,
            Err(ImageError::TooLarge { limit: 49151 })
        ));

        let home = cranky_test_utils::TestHome::new("images-held");
        std::fs::create_dir_all(home.path()).unwrap();
        let path = home.path().join("a.svg");
        std::fs::write(
            &path,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#,
        )
        .unwrap();
        let picture = file_within(&path, 128, ImageLimits::new(64, 1024, 8)).unwrap();
        assert_eq!(picture.size(), Size::new(64, 64));
        let refused = file_within(&path, 128, ImageLimits::new(64, 8, 8));
        assert!(matches!(refused, Err(ImageError::TooLarge { limit: 8 })));
    }

    #[test]
    fn a_path_that_is_no_file_is_a_read_error() {
        let found = picture_of_file(Path::new("/dev/null"), 128);
        assert!(matches!(found, Err(ImageError::Read { .. })));
    }
}
