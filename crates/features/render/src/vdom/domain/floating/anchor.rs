//! The screen edges a panel is anchored to, as vertical and horizontal anchors packed into one
//! value.
//!
//! Also the bit each edge takes, and the layer-shell option types a panel spec carries: its layer,
//! exclusive zone and keyboard interactivity.
use serde::{Deserialize, Serialize};

const TOP_FLAG: u8 = 1 << 0;
const BOTTOM_FLAG: u8 = 1 << 1;
const LEFT_FLAG: u8 = 1 << 2;
const RIGHT_FLAG: u8 = 1 << 3;

/// Vertical edge anchor for floating panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalAnchor {
    /// Anchored to neither the top nor the bottom edge.
    #[default]
    None,
    /// Anchored to the top edge.
    Top,
    /// Anchored to the bottom edge.
    Bottom,
    /// Anchored to both edges, so it stretches between them.
    Both,
}

impl VerticalAnchor {
    /// Anchors the top edge as well, keeping the bottom one if it was anchored.
    #[must_use]
    pub const fn with_top(self) -> Self {
        match self {
            Self::None | Self::Top => Self::Top,
            Self::Bottom | Self::Both => Self::Both,
        }
    }

    /// Anchors the bottom edge as well, keeping the top one if it was anchored.
    #[must_use]
    pub const fn with_bottom(self) -> Self {
        match self {
            Self::None | Self::Bottom => Self::Bottom,
            Self::Top | Self::Both => Self::Both,
        }
    }

    #[must_use]
    pub(crate) const fn to_flags(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Top => TOP_FLAG,
            Self::Bottom => BOTTOM_FLAG,
            Self::Both => TOP_FLAG | BOTTOM_FLAG,
        }
    }
}

/// Horizontal edge anchor for floating panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HorizontalAnchor {
    /// Anchored to neither the left nor the right edge.
    #[default]
    None,
    /// Anchored to the left edge.
    Left,
    /// Anchored to the right edge.
    Right,
    /// Anchored to both edges, so it stretches between them.
    Both,
}

impl HorizontalAnchor {
    /// Anchors the left edge as well, keeping the right one if it was anchored.
    #[must_use]
    pub const fn with_left(self) -> Self {
        match self {
            Self::None | Self::Left => Self::Left,
            Self::Right | Self::Both => Self::Both,
        }
    }

    /// Anchors the right edge as well, keeping the left one if it was anchored.
    #[must_use]
    pub const fn with_right(self) -> Self {
        match self {
            Self::None | Self::Right => Self::Right,
            Self::Left | Self::Both => Self::Both,
        }
    }

    #[must_use]
    pub(crate) const fn to_flags(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Left => LEFT_FLAG,
            Self::Right => RIGHT_FLAG,
            Self::Both => LEFT_FLAG | RIGHT_FLAG,
        }
    }
}

/// Wayland Layer-Shell anchor configuration for floating panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(from = "PanelAnchorHelper")]
pub struct PanelAnchor {
    flags: u8,
}

impl Serialize for PanelAnchor {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("PanelAnchor", 4)?;
        state.serialize_field("top", &self.top())?;
        state.serialize_field("bottom", &self.bottom())?;
        state.serialize_field("left", &self.left())?;
        state.serialize_field("right", &self.right())?;
        state.end()
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PanelAnchorHelper {
    Flags {
        #[serde(default)]
        top: bool,
        #[serde(default)]
        bottom: bool,
        #[serde(default)]
        left: bool,
        #[serde(default)]
        right: bool,
    },
    List(Vec<String>),
    Single(String),
}

fn parse_anchor_str(name: &str) -> u8 {
    match name.to_lowercase().as_str() {
        "top" => TOP_FLAG,
        "bottom" => BOTTOM_FLAG,
        "left" => LEFT_FLAG,
        "right" => RIGHT_FLAG,
        "top_left" | "top-left" => TOP_FLAG | LEFT_FLAG,
        "top_right" | "top-right" => TOP_FLAG | RIGHT_FLAG,
        "bottom_left" | "bottom-left" => BOTTOM_FLAG | LEFT_FLAG,
        "bottom_right" | "bottom-right" => BOTTOM_FLAG | RIGHT_FLAG,
        _ => 0,
    }
}

/// The union of the flags present, one per anchored edge.
fn union_of_flags(edges: &[Option<u8>]) -> u8 {
    edges.iter().flatten().fold(0, |acc, flag| acc | flag)
}

impl From<PanelAnchorHelper> for PanelAnchor {
    fn from(helper: PanelAnchorHelper) -> Self {
        match helper {
            PanelAnchorHelper::Flags {
                top,
                bottom,
                left,
                right,
            } => Self::from_flags(union_of_flags(&[
                top.then_some(TOP_FLAG),
                bottom.then_some(BOTTOM_FLAG),
                left.then_some(LEFT_FLAG),
                right.then_some(RIGHT_FLAG),
            ])),
            PanelAnchorHelper::List(list) => Self::from_flags(
                list.iter()
                    .fold(0, |acc, item| acc | parse_anchor_str(item)),
            ),
            PanelAnchorHelper::Single(name) => Self::from_flags(parse_anchor_str(&name)),
        }
    }
}

impl PanelAnchor {
    #[must_use]
    pub(crate) const fn from_flags(flags: u8) -> Self {
        Self { flags }
    }

    /// Creates a new `PanelAnchor` with explicit edge flags.
    #[must_use]
    pub const fn new(vertical: VerticalAnchor, horizontal: HorizontalAnchor) -> Self {
        Self {
            flags: vertical.to_flags() | horizontal.to_flags(),
        }
    }

    #[must_use]
    pub(crate) const fn none() -> Self {
        Self { flags: 0 }
    }

    /// An anchor to all four edges.
    #[must_use]
    pub const fn all() -> Self {
        Self {
            flags: TOP_FLAG | BOTTOM_FLAG | LEFT_FLAG | RIGHT_FLAG,
        }
    }

    /// Whether the panel is anchored to the top edge.
    #[must_use]
    pub const fn top(self) -> bool {
        (self.flags & TOP_FLAG) != 0
    }

    /// Whether the panel is anchored to the bottom edge.
    #[must_use]
    pub const fn bottom(self) -> bool {
        (self.flags & BOTTOM_FLAG) != 0
    }

    /// Whether the panel is anchored to the left edge.
    #[must_use]
    pub const fn left(self) -> bool {
        (self.flags & LEFT_FLAG) != 0
    }

    /// Whether the panel is anchored to the right edge.
    #[must_use]
    pub const fn right(self) -> bool {
        (self.flags & RIGHT_FLAG) != 0
    }
}

/// The layer-shell layer a panel lives on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelLayer {
    /// Below every window.
    Background,
    /// Above the background, below windows.
    Bottom,
    /// Above windows.
    #[default]
    Top,
    /// Above everything, fullscreen windows included.
    Overlay,
}

/// The space a panel reserves along its edge, as layer-shell defines it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "ExclusiveZoneHelper")]
pub struct ExclusiveZone(i32);

#[derive(Deserialize)]
#[serde(untagged)]
enum ExclusiveZoneHelper {
    Number(i32),
    Named(String),
}

impl From<ExclusiveZoneHelper> for ExclusiveZone {
    fn from(helper: ExclusiveZoneHelper) -> Self {
        match helper {
            ExclusiveZoneHelper::Number(value) => Self::new(value),
            ExclusiveZoneHelper::Named(name) => match name.to_lowercase().as_str() {
                "auto" => Self::auto(),
                _ => Self::none(),
            },
        }
    }
}

impl ExclusiveZone {
    /// Wraps a zone as a layer-shell value, negative to ignore other surfaces' zones.
    #[must_use]
    pub const fn new(value: i32) -> Self {
        Self(value)
    }

    #[must_use]
    pub(crate) const fn auto() -> Self {
        Self(-1)
    }

    #[must_use]
    pub(crate) const fn none() -> Self {
        Self(0)
    }
}

/// How a panel takes keyboard input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardInteractivity {
    /// It takes none.
    #[default]
    None,
    /// It takes it all while it is shown.
    Exclusive,
    /// It takes it when the person focuses it.
    OnDemand,
}
