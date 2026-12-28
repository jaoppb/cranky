//! The values a canvas draws from: the buffer it paints into, shapes, strokes and images.
use cranky_primitives::color::DrawingColor;
use cranky_primitives::geometry::{LogicalPx, Rect, Scale, Size};

/// The pixel buffer a canvas paints into: RGBA bytes laid out in rows of `size` physical pixels,
/// and the scale from the logical pixels draw requests use to those physical pixels.
#[derive(Debug)]
pub struct PaintTarget<'a> {
    pixels: &'a mut [u8],
    size: Size,
    scale: Scale,
}

impl<'a> PaintTarget<'a> {
    /// Targets `pixels`, a buffer of `size` physical pixels drawn into at `scale`.
    #[must_use]
    pub const fn new(pixels: &'a mut [u8], size: Size, scale: Scale) -> Self {
        Self {
            pixels,
            size,
            scale,
        }
    }

    #[must_use]
    pub(crate) const fn size(&self) -> Size {
        self.size
    }

    #[must_use]
    pub(crate) const fn scale(&self) -> Scale {
        self.scale
    }

    #[must_use]
    pub(crate) const fn into_pixels(self) -> &'a mut [u8] {
        self.pixels
    }
}

/// A rectangle in logical pixels with rounded corners of one radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoundedRect {
    x: LogicalPx,
    y: LogicalPx,
    width: LogicalPx,
    height: LogicalPx,
    radius: LogicalPx,
}

impl RoundedRect {
    /// Covers `rect` with corners of `radius`; coordinates outside `i16` and sizes outside `u16`
    /// count as 0.
    #[must_use]
    pub fn new(rect: Rect, radius: LogicalPx) -> Self {
        Self {
            x: LogicalPx::new(f32::from(i16::try_from(rect.x()).unwrap_or(0))),
            y: LogicalPx::new(f32::from(i16::try_from(rect.y()).unwrap_or(0))),
            width: LogicalPx::new(f32::from(u16::try_from(rect.width()).unwrap_or(0))),
            height: LogicalPx::new(f32::from(u16::try_from(rect.height()).unwrap_or(0))),
            radius,
        }
    }

    /// The part of this rectangle that keeps its left edge and is `width` wide.
    #[must_use]
    pub const fn with_width(self, width: LogicalPx) -> Self {
        Self { width, ..self }
    }

    /// The part of this rectangle that keeps its bottom edge and is `height` tall.
    #[must_use]
    pub fn with_bottom_height(self, height: LogicalPx) -> Self {
        Self {
            y: LogicalPx::new(self.y.value() + (self.height.value() - height.value())),
            height,
            ..self
        }
    }

    #[must_use]
    pub(crate) const fn x(&self) -> LogicalPx {
        self.x
    }

    #[must_use]
    pub(crate) const fn y(&self) -> LogicalPx {
        self.y
    }

    /// The width of the shape in logical pixels.
    #[must_use]
    pub const fn width(&self) -> LogicalPx {
        self.width
    }

    /// The height of the shape in logical pixels.
    #[must_use]
    pub const fn height(&self) -> LogicalPx {
        self.height
    }

    #[must_use]
    pub(crate) const fn radius(&self) -> LogicalPx {
        self.radius
    }

    /// Whether `area` reaches outside this rectangle.
    #[must_use]
    pub(crate) fn is_exceeded_by(&self, area: &Rect) -> bool {
        let left = f64::from(area.x());
        let top = f64::from(area.y());
        let right = left + f64::from(area.width());
        let bottom = top + f64::from(area.height());
        let clip_left = f64::from(self.x.value());
        let clip_top = f64::from(self.y.value());
        left < clip_left
            || top < clip_top
            || right > clip_left + f64::from(self.width.value())
            || bottom > clip_top + f64::from(self.height.value())
    }
}

/// Where an image is drawn and which part of it stays visible.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImagePlacement {
    area: Rect,
    clip: RoundedRect,
}

impl ImagePlacement {
    /// Stretches the image over `area` and keeps only what falls inside `clip`.
    #[must_use]
    pub const fn new(area: Rect, clip: RoundedRect) -> Self {
        Self { area, clip }
    }

    /// Stretches the image over `area` and keeps all of it: the clip is `area` with square
    /// corners.
    #[must_use]
    pub fn unclipped(area: Rect) -> Self {
        Self::new(area, RoundedRect::new(area, LogicalPx::new(0.0)))
    }

    /// The area the image is stretched over, in logical pixels.
    #[must_use]
    pub const fn area(&self) -> Rect {
        self.area
    }

    /// The rounded box that bounds what stays visible.
    #[must_use]
    pub const fn clip(&self) -> RoundedRect {
        self.clip
    }
}

/// One side of a border: its width in logical pixels and its paint.
#[derive(Debug, Clone, PartialEq)]
pub struct BorderSide {
    width: LogicalPx,
    color: Option<DrawingColor>,
}

impl BorderSide {
    /// A side of `width`; with no `color` it keeps its room at the corners and draws nothing.
    #[must_use]
    pub const fn new(width: LogicalPx, color: Option<DrawingColor>) -> Self {
        Self { width, color }
    }

    /// The width of the side in logical pixels.
    #[must_use]
    pub const fn width(&self) -> LogicalPx {
        self.width
    }

    /// The paint of the side, if it has one.
    #[must_use]
    pub const fn color(&self) -> Option<&DrawingColor> {
        self.color.as_ref()
    }
}

/// How a border is drawn: a width and a paint for each of its four sides.
#[derive(Debug, Clone, PartialEq)]
pub struct BorderStroke {
    sides: [BorderSide; 4],
}

impl BorderStroke {
    /// A border of `width` in `color` on every side.
    #[must_use]
    pub fn new(color: DrawingColor, width: LogicalPx) -> Self {
        let side = BorderSide::new(width, Some(color));
        Self::from_sides([side.clone(), side.clone(), side.clone(), side])
    }

    /// A border of the `sides` given as top, right, bottom and left.
    #[must_use]
    pub const fn from_sides(sides: [BorderSide; 4]) -> Self {
        Self { sides }
    }

    /// The sides as top, right, bottom and left.
    #[must_use]
    pub const fn sides(&self) -> &[BorderSide; 4] {
        &self.sides
    }

    /// The paint and width all four sides share, or `None` when they differ or are unpainted.
    #[must_use]
    pub(crate) fn even(&self) -> Option<(&DrawingColor, LogicalPx)> {
        let [top, rest @ ..] = &self.sides;
        let color = top.color()?;
        rest.iter()
            .all(|side| side == top)
            .then_some((color, top.width()))
    }
}

/// A decoded image: straight RGBA bytes in rows of `size` pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaImage<'a> {
    data: &'a [u8],
    size: Size,
}

impl<'a> RgbaImage<'a> {
    /// The image whose `size` pixels are `data`.
    #[must_use]
    pub const fn new(data: &'a [u8], size: Size) -> Self {
        Self { data, size }
    }

    #[must_use]
    pub(crate) const fn data(&self) -> &'a [u8] {
        self.data
    }

    /// The size of the image in pixels.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }
}
