//! The screen edge a bar sits on and the orientation that follows from it.
use serde::Deserialize;

/// The screen edge a bar sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    /// The top edge; the default.
    #[default]
    Top,
    /// The bottom edge.
    Bottom,
    /// The left edge.
    Left,
    /// The right edge.
    Right,
}

/// The direction a bar runs along its edge, which decides whether its content flows in a row or in
/// a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    /// A bar on the top or bottom edge.
    Horizontal,
    /// A bar on the left or right edge.
    Vertical,
}

impl Edge {
    /// The orientation of a bar on this edge: vertical on the left and right edges, horizontal on
    /// the others.
    #[must_use]
    pub const fn orientation(self) -> Orientation {
        match self {
            Self::Top | Self::Bottom => Orientation::Horizontal,
            Self::Left | Self::Right => Orientation::Vertical,
        }
    }

    /// The lowercase name scripts and stylesheets use for this edge.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// The edge a lowercase name stands for, or `None` when it names no edge.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Top, Self::Bottom, Self::Left, Self::Right]
            .into_iter()
            .find(|edge| edge.as_str() == name)
    }
}

impl Orientation {
    /// The lowercase name scripts use for this orientation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_orientation_follows_the_edge() {
        assert_eq!(Edge::Top.orientation(), Orientation::Horizontal);
        assert_eq!(Edge::Bottom.orientation(), Orientation::Horizontal);
        assert_eq!(Edge::Left.orientation(), Orientation::Vertical);
        assert_eq!(Edge::Right.orientation(), Orientation::Vertical);
    }

    #[test]
    fn test_names_round_trip_and_unknown_names_are_none() {
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            assert_eq!(Edge::from_name(edge.as_str()), Some(edge));
        }
        assert_eq!(Edge::from_name("Right"), None);
        assert_eq!(Edge::from_name("middle"), None);
    }

    #[test]
    fn test_orientation_names() {
        assert_eq!(Orientation::Horizontal.as_str(), "horizontal");
        assert_eq!(Orientation::Vertical.as_str(), "vertical");
    }
}
