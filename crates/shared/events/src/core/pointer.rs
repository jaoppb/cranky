//! Pointer input, surface lifecycle and interaction events.

use cranky_primitives::geometry::Position;

/// A pointer button as the compositor names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PointerButton {
    /// The primary button.
    Left,
    /// The wheel button.
    Middle,
    /// The secondary button.
    Right,
    /// The side button, usually at the thumb.
    Side,
    /// The extra button, beside the side button.
    Extra,
    /// The forward button.
    Forward,
    /// The back button.
    Back,
    /// A button this enum does not name, by its raw code.
    Other(u32),
}

impl PointerButton {
    /// The button for a Linux input event code, or `Other` when it names none of them.
    #[must_use]
    pub const fn from_raw(button: u32) -> Self {
        match button {
            0x110 => Self::Left,
            0x111 => Self::Right,
            0x112 => Self::Middle,
            0x113 => Self::Side,
            0x114 => Self::Extra,
            0x115 => Self::Forward,
            0x116 => Self::Back,
            other => Self::Other(other),
        }
    }

    /// The button a script calls `name`, or `None` when it is not a button name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "middle" => Some(Self::Middle),
            "side" => Some(Self::Side),
            "extra" => Some(Self::Extra),
            "forward" => Some(Self::Forward),
            "back" => Some(Self::Back),
            other => other.parse::<u32>().ok().map(Self::from_raw).or_else(|| {
                other
                    .strip_prefix("0x")
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .map(Self::from_raw)
            }),
        }
    }
}

/// The direction a scroll moves in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollAxis {
    /// Sideways.
    Horizontal,
    /// Up and down.
    Vertical,
}

/// What turned a scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ScrollSource {
    /// A wheel, which moves in notches; also what a compositor that names no source means.
    #[default]
    Wheel,
    /// A finger on a touchpad or screen, or another device that moves continuously.
    Finger,
}

/// How far a scroll moved along its axis, in the compositor's units.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct ScrollDelta(f64);

impl ScrollDelta {
    /// Wraps a scroll distance as given.
    #[must_use]
    pub const fn new(value: f64) -> Self {
        Self(value)
    }

    /// The distance as given, signed along its axis.
    #[must_use]
    pub const fn value(self) -> f64 {
        self.0
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
/// Which surface of the bar a pointer event happened on.
pub enum SurfaceKind {
    /// The bar itself.
    #[default]
    Bar,
    /// A popup.
    Popup,
    /// A panel.
    Panel,
}

/// One thing the pointer did, with where it happened.
#[derive(Debug, Clone, PartialEq)]
pub enum PointerEvent {
    /// The pointer entered a surface.
    PointerEnter {
        /// The surface it entered.
        surface: SurfaceKind,
        /// Where it is on that surface, in logical pixels.
        pos: Position,
    },
    /// The pointer left a surface.
    PointerLeave {
        /// The surface it left.
        surface: SurfaceKind,
    },
    /// The pointer moved over a surface.
    PointerMotion {
        /// The surface it is over.
        surface: SurfaceKind,
        /// Where it is on that surface, in logical pixels.
        pos: Position,
    },
    /// A button went down.
    ButtonPress {
        /// The surface the button went down on.
        surface: SurfaceKind,
        /// The button that went down.
        button: PointerButton,
        /// Where the pointer was, in logical pixels.
        pos: Position,
    },
    /// A button came up.
    ButtonRelease {
        /// The surface the button came up on.
        surface: SurfaceKind,
        /// The button that came up.
        button: PointerButton,
        /// Where the pointer was, in logical pixels.
        pos: Position,
    },
    /// A button went down and came up on the same surface.
    Click {
        /// The surface that was clicked.
        surface: SurfaceKind,
        /// The button that clicked.
        button: PointerButton,
        /// Where the click happened, in logical pixels.
        pos: Position,
    },
    /// The wheel or a touchpad scrolled.
    Scroll {
        /// The surface it scrolled over.
        surface: SurfaceKind,
        /// The direction it scrolled in.
        axis: ScrollAxis,
        /// How far it scrolled.
        amount: ScrollDelta,
        /// What turned it.
        source: ScrollSource,
    },
}

impl PointerEvent {
    /// The surface the event happened on.
    #[must_use]
    pub const fn surface(&self) -> SurfaceKind {
        match self {
            Self::PointerEnter { surface, .. }
            | Self::PointerLeave { surface }
            | Self::PointerMotion { surface, .. }
            | Self::ButtonPress { surface, .. }
            | Self::ButtonRelease { surface, .. }
            | Self::Click { surface, .. }
            | Self::Scroll { surface, .. } => *surface,
        }
    }
}

/// A change in the life of a floating surface that no pointer event describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceLifecycleEvent {
    /// A popup was dismissed.
    PopupDismissed,
    /// A panel was dismissed.
    PanelDismissed,
}

/// Anything a surface tells the modules that own it.
#[derive(Debug, Clone, PartialEq)]
pub enum InteractionEvent {
    /// A pointer event.
    Pointer(PointerEvent),
    /// A change in a floating surface's life.
    Lifecycle(SurfaceLifecycleEvent),
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
/// The compositor's serial for an input event, which popup grabs need.
pub struct PointerSerial(u32);

impl PointerSerial {
    /// Wraps a serial as the compositor sent it.
    #[must_use]
    pub const fn new(serial: u32) -> Self {
        Self(serial)
    }

    /// The serial as a number.
    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

impl std::fmt::Display for PointerSerial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl PointerButton {
        #[must_use]
        pub(crate) const fn to_raw(self) -> u32 {
            match self {
                Self::Left => 0x110,
                Self::Right => 0x111,
                Self::Middle => 0x112,
                Self::Side => 0x113,
                Self::Extra => 0x114,
                Self::Forward => 0x115,
                Self::Back => 0x116,
                Self::Other(raw) => raw,
            }
        }
    }
}
