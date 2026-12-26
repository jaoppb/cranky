//! Shrinking a picture by halves, so that the bilinear draw that follows never skips pixels.

use cranky_primitives::geometry::Size;

/// The bytes of one pixel.
const PIXEL: usize = 4;

/// `pixels`, the premultiplied rows of a picture of `size`, averaged in pairs along each axis
/// that is still at least twice as long as `target` (width, height) pixels, and the size left.
pub(super) fn halve_towards(
    mut pixels: Vec<u8>,
    size: Size,
    target: (f32, f32),
) -> (Vec<u8>, Size) {
    let (mut width, mut height) = (size.width(), size.height());
    while is_twice(width, target.0) {
        pixels = halve_columns(&pixels, width);
        width = width.div_ceil(2);
    }
    while is_twice(height, target.1) {
        pixels = halve_rows(&pixels, width);
        height = height.div_ceil(2);
    }
    (pixels, Size::new(width, height))
}

fn is_twice(length: u32, target: f32) -> bool {
    length > 1 && f32::from(u16::try_from(length).unwrap_or(u16::MAX)) >= target * 2.0
}

fn row_bytes(width: u32) -> usize {
    usize::try_from(width)
        .unwrap_or(usize::MAX)
        .saturating_mul(PIXEL)
        .max(PIXEL)
}

/// The rows of `width` pixels in `pixels` with each pair of neighbours averaged; an odd last
/// column is kept.
fn halve_columns(pixels: &[u8], width: u32) -> Vec<u8> {
    pixels
        .chunks_exact(row_bytes(width))
        .flat_map(|row| row.chunks(PIXEL * 2))
        .flat_map(|pair| {
            let (left, right) = pair.split_at(PIXEL.min(pair.len()));
            let right = if right.is_empty() { left } else { right };
            left.iter().zip(right).map(average)
        })
        .collect()
}

/// The rows of `width` pixels in `pixels` with each pair of rows averaged; an odd last row is
/// kept.
fn halve_rows(pixels: &[u8], width: u32) -> Vec<u8> {
    let row = row_bytes(width);
    pixels
        .chunks(row.saturating_mul(2))
        .flat_map(|pair| {
            let (top, bottom) = pair.split_at(row.min(pair.len()));
            let bottom = if bottom.is_empty() { top } else { bottom };
            top.iter().zip(bottom).map(average)
        })
        .collect()
}

/// The mean of two channels, halves rounded up.
fn average((first, second): (&u8, &u8)) -> u8 {
    let sum = u16::from(*first).saturating_add(u16::from(*second));
    u8::try_from(sum.div_ceil(2)).unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(levels: &[u8]) -> Vec<u8> {
        levels.iter().flat_map(|level| [*level; PIXEL]).collect()
    }

    #[test]
    fn neighbours_are_averaged_until_less_than_twice_the_target() {
        let (pixels, size) = halve_towards(grey(&[0, 100, 200, 40]), Size::new(4, 1), (1.0, 1.0));
        assert_eq!(size, Size::new(1, 1));
        assert_eq!(pixels, grey(&[85]));
    }

    #[test]
    fn rows_are_averaged_and_an_odd_one_is_kept() {
        let (pixels, size) = halve_towards(grey(&[0, 100, 60]), Size::new(1, 3), (1.0, 1.5));
        assert_eq!(size, Size::new(1, 2));
        assert_eq!(pixels, grey(&[50, 60]));
    }

    #[test]
    fn an_odd_column_is_kept() {
        let (pixels, size) = halve_towards(grey(&[0, 100, 60]), Size::new(3, 1), (1.5, 1.0));
        assert_eq!(size, Size::new(2, 1));
        assert_eq!(pixels, grey(&[50, 60]));
    }

    #[test]
    fn a_picture_near_its_target_is_untouched() {
        let (pixels, size) = halve_towards(grey(&[1, 2, 3]), Size::new(3, 1), (2.0, 1.0));
        assert_eq!((pixels, size), (grey(&[1, 2, 3]), Size::new(3, 1)));
    }
}
