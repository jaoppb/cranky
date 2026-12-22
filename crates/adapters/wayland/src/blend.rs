//! The pixel kernels of compositing: rectangles of physical pixels, planes of premultiplied
//! ARGB8888 pixels, and the row-wise blend of layers over a base, clipped to a rectangle.
use cranky_primitives::Size;

/// Bytes in one pixel of the premultiplied ARGB8888 buffers.
const BYTES_PER_PIXEL: i64 = 4;

/// A rectangle of physical pixels: where a layer sits, what changed, what to rebuild.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    x: i64,
    y: i64,
    width: i64,
    height: i64,
}

impl Area {
    /// The rectangle `width` by `height` pixels with its top left corner at (`x`, `y`): `origin` and
    /// `size`.
    #[must_use]
    pub const fn new((x, y): (i64, i64), (width, height): (i64, i64)) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The rectangle of a buffer of `size` anchored at the origin.
    #[must_use]
    pub fn of_size(size: Size) -> Self {
        Self::new((0, 0), (i64::from(size.width()), i64::from(size.height())))
    }

    /// The left edge.
    #[must_use]
    pub const fn x(&self) -> i64 {
        self.x
    }

    /// The top edge.
    #[must_use]
    pub const fn y(&self) -> i64 {
        self.y
    }

    /// How many pixels wide.
    #[must_use]
    pub const fn width(&self) -> i64 {
        self.width
    }

    /// How many pixels tall.
    #[must_use]
    pub const fn height(&self) -> i64 {
        self.height
    }

    /// Whether it holds no pixel.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    const fn right(&self) -> i64 {
        self.x.saturating_add(self.width)
    }

    const fn bottom(&self) -> i64 {
        self.y.saturating_add(self.height)
    }

    /// The part of this rectangle inside `other`, empty when they do not meet.
    #[must_use]
    pub fn clipped(self, other: Self) -> Self {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        let (width, height) = (right.saturating_sub(left), bottom.saturating_sub(top));
        if width <= 0 || height <= 0 {
            return Self::default();
        }
        Self::new((left, top), (width, height))
    }

    /// The smallest rectangle holding both; an empty one is ignored.
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let left = self.x.min(other.x);
        let top = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Self::new(
            (left, top),
            (right.saturating_sub(left), bottom.saturating_sub(top)),
        )
    }
}

/// The byte index of pixel (`x`, `y`) of a buffer `width` pixels wide.
fn pixel_index(x: i64, y: i64, width: i64) -> Option<usize> {
    let index = y
        .checked_mul(width)?
        .checked_add(x)?
        .checked_mul(BYTES_PER_PIXEL)?;
    usize::try_from(index).ok()
}

/// The bytes of one row of `len` bytes at byte `start` of `data`, cut short where `data` ends.
fn row_of(data: &[u8], start: usize, len: usize) -> &[u8] {
    let rest = data.get(start..).unwrap_or_default();
    rest.get(..len).unwrap_or(rest)
}

/// [`row_of`] for writing.
fn row_of_mut(data: &mut [u8], start: usize, len: usize) -> &mut [u8] {
    let rest = data.get_mut(start..).unwrap_or_default();
    let take = len.min(rest.len());
    rest.get_mut(..take).unwrap_or_default()
}

/// The byte length of `pixels` pixels.
fn byte_len(pixels: i64) -> Option<usize> {
    usize::try_from(pixels.checked_mul(BYTES_PER_PIXEL)?).ok()
}

/// Premultiplied ARGB8888 pixels laid out in rows `width` pixels wide.
#[derive(Debug, Clone, Copy)]
pub struct Plane<'data> {
    data: &'data [u8],
    width: i64,
}

impl<'data> Plane<'data> {
    /// `data` read as rows `width` pixels wide.
    #[must_use]
    pub const fn new(data: &'data [u8], width: i64) -> Self {
        Self { data, width }
    }

    /// The bytes of the row of `area` that starts at row `row`, as far as the plane holds them.
    fn row(&self, area: Area, row: i64) -> &'data [u8] {
        let len = byte_len(area.width()).unwrap_or(0);
        pixel_index(area.x(), row, self.width)
            .map_or(&[][..], |start| row_of(self.data, start, len))
    }
}

/// [`Plane`] borrowed for writing.
#[derive(Debug)]
pub struct PlaneMut<'data> {
    data: &'data mut [u8],
    width: i64,
}

impl<'data> PlaneMut<'data> {
    /// `data` written as rows `width` pixels wide.
    #[must_use]
    pub const fn new(data: &'data mut [u8], width: i64) -> Self {
        Self { data, width }
    }

    /// The bytes of the row of `area` that starts at row `row`, as many as `len` and as the plane
    /// holds.
    fn row_mut(&mut self, area: Area, (row, len): (i64, usize)) -> &mut [u8] {
        let start = pixel_index(area.x(), row, self.width);
        let max = byte_len(area.width()).unwrap_or(0).min(len);
        match start {
            Some(start) => row_of_mut(self.data, start, max),
            None => &mut [],
        }
    }
}

/// Copies `area` of `src` into the same place of `dst`, as far as both hold it.
pub(crate) fn copy_area(dst: &mut PlaneMut<'_>, src: Plane<'_>, area: Area) {
    for row in area.y()..area.bottom() {
        let source = src.row(area, row);
        let target = dst.row_mut(area, (row, source.len()));
        let count = source.len().min(target.len());
        if let (Some(target), Some(source)) = (target.get_mut(..count), source.get(..count)) {
            target.copy_from_slice(source);
        }
    }
}

/// One layer to blend: its pixels and the rectangle they cover, in physical pixels.
#[derive(Debug, Clone)]
pub struct Layer {
    area: Area,
    data: Vec<u8>,
}

impl Layer {
    /// A layer covering `area` with `data`, `area.width() * area.height() * 4` premultiplied bytes.
    #[must_use]
    pub const fn new(area: Area, data: Vec<u8>) -> Self {
        Self { area, data }
    }
}

/// Rebuilds `clip` of `dst`: `base` copied over it, then every layer that touches it blended over,
/// bottom to top.
pub fn rebuild(dst: PlaneMut<'_>, base: Plane<'_>, (layers, clip): (&[Layer], Area)) {
    let pairs = layers
        .iter()
        .map(|layer| (layer.area, layer.data.as_slice()));
    rebuild_from(dst, base, (pairs, clip));
}

/// [`rebuild`] over borrowed layers.
pub(crate) fn rebuild_from<'data>(
    mut dst: PlaneMut<'_>,
    base: Plane<'_>,
    (layers, clip): (impl Iterator<Item = (Area, &'data [u8])>, Area),
) {
    if clip.is_empty() {
        return;
    }
    copy_area(&mut dst, base, clip);
    for (area, data) in layers {
        let source = Plane::new(data, area.width());
        blend_area(&mut dst, (source, area), clip);
    }
}

/// Blends the part of the layer `source` covers `area` with that is inside `clip` over `dst`, row
/// by row.
pub(crate) fn blend_area(dst: &mut PlaneMut<'_>, (source, area): (Plane<'_>, Area), clip: Area) {
    let part = area.clipped(clip);
    for row in part.y()..part.bottom() {
        let local = Area::new(
            (
                part.x().saturating_sub(area.x()),
                row.saturating_sub(area.y()),
            ),
            (part.width(), 1),
        );
        let src_row = source.row(local, local.y());
        blend_row(dst.row_mut(part, (row, src_row.len())), src_row);
    }
}

/// Premultiplied source-over of one row, the opaque and the transparent pixel short-cut:
/// `out = src + round(dst * (255 - src_alpha) / 255)` for each of the four channels.
fn blend_row(dst: &mut [u8], src: &[u8]) {
    let (dst_pixels, _) = dst.as_chunks_mut::<4>();
    let (src_pixels, _) = src.as_chunks::<4>();
    for (dst_pixel, src_pixel) in dst_pixels.iter_mut().zip(src_pixels) {
        match src_pixel.last().copied() {
            Some(u8::MAX) => *dst_pixel = *src_pixel,
            Some(0) | None => {}
            Some(alpha) => blend_pixel(dst_pixel, *src_pixel, alpha),
        }
    }
}

/// `src` over `dst` for a source of `alpha`, neither opaque nor transparent.
fn blend_pixel(dst: &mut [u8; 4], src: [u8; 4], alpha: u8) {
    let inverse = 255_u32.saturating_sub(u32::from(alpha));
    for (dst_channel, src_channel) in dst.iter_mut().zip(src) {
        let scaled = u32::from(*dst_channel)
            .saturating_mul(inverse)
            .saturating_add(128);
        let rounded = scaled.saturating_add(scaled >> 8) >> 8;
        let out = u32::from(src_channel).saturating_add(rounded).min(255);
        *dst_channel = u8::try_from(out).unwrap_or(u8::MAX);
    }
}
