//! Pixels as an app sends them, checked before anything is made of them.
use super::errors::ImageError;
use super::limits::SOURCE_CEILING;
use super::picture::Picture;
use cranky_primitives::{BinaryData, Size};

/// The longest side, in pixels, of a picture that is decoded to be held.
pub const MAX_DECODED_SIDE: u32 = 4096;

/// Rows of pixels and what their sender says of them; none of it is trusted until
/// [`RawPixels::picture`] has checked it.
#[derive(Clone, PartialEq, Eq)]
pub struct RawPixels {
    width: i32,
    height: i32,
    rowstride: i32,
    alpha: Alpha,
    samples: (i32, i32),
    data: Vec<u8>,
}

/// Whether the sender says its pixels carry an alpha channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alpha {
    /// Four channels, the last one alpha.
    Present,
    /// Three channels.
    Absent,
}

impl Alpha {
    const fn channels(self) -> i32 {
        match self {
            Self::Present => 4,
            Self::Absent => 3,
        }
    }
}

/// The checked measures of the rows.
#[derive(Debug, Clone, Copy)]
struct Layout {
    size: Size,
    stride: usize,
    row: usize,
    channels: usize,
}

impl RawPixels {
    /// Pixels of `size` (width, height, rowstride), `samples` being bits per sample and channels.
    /// `data` longer than 64 MiB, the most any limit allows, is not kept, so the result is refused without a copy.
    #[must_use]
    pub fn new(
        (width, height, rowstride): (i32, i32, i32),
        (alpha, samples): (Alpha, (i32, i32)),
        data: &[u8],
    ) -> Self {
        let fits = u64::try_from(data.len()).is_ok_and(|length| length <= SOURCE_CEILING);
        Self {
            width,
            height,
            rowstride,
            alpha,
            samples,
            data: if fits { data.to_vec() } else { Vec::new() },
        }
    }

    /// How many bytes of pixels are kept.
    pub(crate) const fn len(&self) -> usize {
        self.data.len()
    }

    /// The straight RGBA picture of these pixels.
    ///
    /// # Errors
    /// [`ImageError::Decode`] when the measures are not those of 8 bit RGB or RGBA rows with
    /// sides from 1 to [`MAX_DECODED_SIDE`], or `data` is too short for them.
    pub fn picture(&self) -> Result<Picture, ImageError> {
        let layout = self.layout().ok_or_else(refused)?;
        let mut pixels = Vec::new();
        for index in 0..layout.size.height() {
            pixels.extend(self.row(layout, index).ok_or_else(refused)?);
        }
        Ok(Picture::new(BinaryData::new(pixels), layout.size))
    }

    fn layout(&self) -> Option<Layout> {
        let (bits, channels) = self.samples;
        if bits != 8 || channels != self.alpha.channels() {
            return None;
        }
        let size = Size::new(side(self.width)?, side(self.height)?);
        let channels = usize::try_from(channels).ok()?;
        let row = usize::try_from(size.width()).ok()?.checked_mul(channels)?;
        let stride = usize::try_from(self.rowstride).ok()?;
        (stride >= row).then_some(Layout {
            size,
            stride,
            row,
            channels,
        })
    }

    /// The row `index` as RGBA, or `None` when `data` ends before it does. The last row need not
    /// be padded to the rowstride.
    fn row(&self, layout: Layout, index: u32) -> Option<impl Iterator<Item = u8> + '_> {
        let start = usize::try_from(index).ok()?.checked_mul(layout.stride)?;
        let row = self.data.get(start..start.checked_add(layout.row)?)?;
        Some(
            row.chunks_exact(layout.channels)
                .flat_map(|pixel| pixel.iter().copied().chain([u8::MAX]).take(4)),
        )
    }
}

impl std::fmt::Debug for RawPixels {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RawPixels")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes", &self.data.len())
            .finish_non_exhaustive()
    }
}

/// `length` as a side a picture may have.
fn side(length: i32) -> Option<u32> {
    u32::try_from(length)
        .ok()
        .filter(|length| (1..=MAX_DECODED_SIDE).contains(length))
}

fn refused() -> ImageError {
    ImageError::Decode("the pixels do not match their description".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(measures: (i32, i32, i32), data: &[u8]) -> RawPixels {
        RawPixels::new(measures, (Alpha::Absent, (8, 3)), data)
    }

    fn bytes(picture: &Result<Picture, ImageError>) -> &[u8] {
        picture.as_ref().unwrap().data().as_slice()
    }

    #[test]
    fn rgb_gains_an_opaque_alpha_and_rgba_keeps_its_own() {
        let three = rgb((2, 1, 6), &[1, 2, 3, 4, 5, 6]).picture();
        assert_eq!(bytes(&three), [1, 2, 3, 255, 4, 5, 6, 255]);
        let four = RawPixels::new((1, 1, 4), (Alpha::Present, (8, 4)), &[1, 2, 3, 4]);
        assert_eq!(bytes(&four.picture()), [1, 2, 3, 4]);
    }

    #[test]
    fn the_padding_of_a_row_is_left_out_and_the_last_row_needs_none() {
        let padded = rgb((1, 2, 5), &[1, 2, 3, 9, 9, 4, 5, 6]).picture();
        assert_eq!(padded.as_ref().unwrap().size(), Size::new(1, 2));
        assert_eq!(bytes(&padded), [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn a_size_that_lies_about_its_data_is_refused() {
        let data = [0; 12];
        for measures in [
            (2, 3, 6),
            (3, 2, 6),
            (0, 1, 6),
            (-1, 1, 6),
            (1, 0, 3),
            (2, 2, 5),
            (1, 1, -3),
            (i32::MAX, i32::MAX, i32::MAX),
            (4097, 1, 12291),
        ] {
            assert!(rgb(measures, &data).picture().is_err(), "{measures:?}");
        }
        assert!(rgb((2, 2, 6), &data).picture().is_ok());
    }

    #[test]
    fn only_eight_bits_and_the_channels_of_the_alpha_flag_are_read() {
        for (alpha, samples) in [
            (Alpha::Absent, (16, 3)),
            (Alpha::Absent, (8, 4)),
            (Alpha::Present, (8, 3)),
        ] {
            let pixels = RawPixels::new((1, 1, 4), (alpha, samples), &[0; 8]);
            assert!(pixels.picture().is_err(), "{alpha:?} {samples:?}");
        }
    }

    #[test]
    fn data_over_the_limit_is_not_kept() {
        let over = vec![0; usize::try_from(SOURCE_CEILING).unwrap() + 1];
        assert!(rgb((1, 1, 3), &over).picture().is_err());
    }
}
