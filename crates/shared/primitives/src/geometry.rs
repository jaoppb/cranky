//! Integer positions, sizes and rects, the logical and physical pixel units, the monitor scale
//! that converts between them, and the offset of a popup from its anchor.
use serde::{Deserialize, Serialize};

/// A point in pixels; either coordinate may be negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    x: i32,
    y: i32,
}

impl Position {
    /// Builds a point from its horizontal and vertical coordinates.
    #[must_use]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// The horizontal coordinate; it grows to the right.
    #[must_use]
    pub const fn x(self) -> i32 {
        self.x
    }

    /// The vertical coordinate; it grows downward.
    #[must_use]
    pub const fn y(self) -> i32 {
        self.y
    }
}

/// A width and height in whole pixels; the caller decides whether they are logical or physical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    width: u32,
    height: u32,
}

impl Size {
    /// Builds a size; zero in either dimension is allowed.
    #[must_use]
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Horizontal extent in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Vertical extent in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }
}

/// An axis-aligned box: its top-left corner and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    position: Position,
    size: Size,
}

impl Rect {
    /// The box whose top-left corner is at `position`, `size` large.
    #[must_use]
    pub const fn new(position: Position, size: Size) -> Self {
        Self { position, size }
    }

    /// The top-left corner of the box.
    #[must_use]
    pub const fn position(&self) -> &Position {
        &self.position
    }

    /// The width and height of the box.
    #[must_use]
    pub const fn size(&self) -> &Size {
        &self.size
    }

    /// The horizontal coordinate of the top-left corner.
    #[must_use]
    pub const fn x(&self) -> i32 {
        self.position.x()
    }

    /// The vertical coordinate of the top-left corner.
    #[must_use]
    pub const fn y(&self) -> i32 {
        self.position.y()
    }

    /// The width of the box in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.size.width()
    }

    /// The height of the box in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.size.height()
    }
}

/// A length in logical pixels, before the monitor's scale is applied.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct LogicalPx(f32);

impl LogicalPx {
    /// Wraps a length already expressed in logical pixels.
    #[must_use]
    pub const fn new(value: f32) -> Self {
        Self(value)
    }

    /// The length as a number of logical pixels.
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }

    /// The length in physical pixels on a monitor of the given scale.
    #[must_use]
    pub fn apply_scale(self, scale: Scale) -> PhysicalPx {
        PhysicalPx::new(self.0 * scale.value())
    }
}

/// A length in physical pixels, after the monitor's scale is applied.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct PhysicalPx(f32);

impl PhysicalPx {
    /// Wraps a length already expressed in physical pixels.
    #[must_use]
    pub const fn new(value: f32) -> Self {
        Self(value)
    }

    /// The length as a number of physical pixels.
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }

    /// The length in logical pixels on a monitor of the given scale, 0 when the scale is 0.
    #[must_use]
    pub fn apply_inverse_scale(self, scale: Scale) -> LogicalPx {
        if scale.value() == 0.0 {
            LogicalPx::new(0.0)
        } else {
            LogicalPx::new(self.0 / scale.value())
        }
    }
}

/// A monitor's output scale factor, physical pixels per logical pixel, as reported by Wayland.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Scale(f32);

impl Scale {
    /// Wraps a factor as given; 0 makes logical conversions collapse to 0 rather than divide by
    /// zero.
    #[must_use]
    pub const fn new(value: f32) -> Self {
        Self(value)
    }

    /// The factor itself: physical pixels per logical pixel.
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }
}

/// The width of the bar's layer surface in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BarWidth(u32);

impl BarWidth {
    /// Wraps a width in logical pixels.
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// The width in logical pixels.
    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// Height of the bar's layer surface in logical pixels, from `height` in `[root]` (30 by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BarHeight(u32);

impl BarHeight {
    /// Wraps a height in logical pixels.
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// The height in logical pixels.
    #[must_use]
    pub const fn value(&self) -> u32 {
        self.0
    }
}

/// Shift of a popup from its anchor, in pixels; deserialises from `{ dx, dy }`, `{ x, y }`, a pair
/// or a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "PopupOffsetHelper")]
pub struct PopupOffset {
    dx: i32,
    dy: i32,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PopupOffsetHelper {
    Map {
        #[serde(alias = "x", default)]
        dx: i32,
        #[serde(alias = "y", default)]
        dy: i32,
    },
    Tuple((i32, i32)),
    List(Vec<i32>),
}

impl From<PopupOffsetHelper> for PopupOffset {
    fn from(helper: PopupOffsetHelper) -> Self {
        match helper {
            PopupOffsetHelper::Map { dx, dy } | PopupOffsetHelper::Tuple((dx, dy)) => {
                Self::new(dx, dy)
            }
            PopupOffsetHelper::List(list) => {
                let dx = list.first().copied().unwrap_or(0);
                let dy = list.get(1).copied().unwrap_or(0);
                Self::new(dx, dy)
            }
        }
    }
}

impl PopupOffset {
    /// Builds an offset from its horizontal and vertical shift.
    #[must_use]
    pub const fn new(dx: i32, dy: i32) -> Self {
        Self { dx, dy }
    }

    /// How far right of its anchor the popup goes; negative is left.
    #[must_use]
    pub const fn dx(self) -> i32 {
        self.dx
    }

    /// How far below its anchor the popup goes; negative is above.
    #[must_use]
    pub const fn dy(self) -> i32 {
        self.dy
    }
}
