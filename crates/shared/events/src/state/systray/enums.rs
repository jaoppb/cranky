//! The closed sets of values a tray item carries: status, category, and the actions a script
//! can trigger on it.
use serde::{Deserialize, Serialize};

/// What a tray item says about itself.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SystrayStatus {
    /// The item is in use.
    Active,
    /// The item is idle, so a tray may hide it.
    Passive,
    /// The item wants the person's attention.
    NeedsAttention,
    /// The item reported a status this enum does not name.
    Unknown,
}

/// An action a script asks a tray item to perform, (de)serialised as its bare name.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(try_from = "String", into = "String")]
pub enum SystrayActionName {
    /// Left click: `ContextMenu` if the item sets `ItemIsMenu` (no fallback), else `Activate`
    /// falling back to `SecondaryActivate`.
    Primary,
    /// Calls the item's `ContextMenu`, falling back to `SecondaryActivate` and then `Activate`.
    ContextMenu,
    /// Opens the menu the item publishes on the bus for scripts to draw, falling back to the
    /// `ContextMenu` chain when it publishes none or it cannot be read.
    Menu,
    /// Calls the item's `Activate` method at the pointer position, or (0, 0) without one.
    Activate,
    /// Calls the item's `SecondaryActivate` method (a middle click in the SNI spec).
    SecondaryActivate,
    /// Sends the item a vertical `Scroll` of -1.
    ScrollUp,
    /// Sends the item a vertical `Scroll` of +1.
    ScrollDown,
    /// Sends the item a horizontal `Scroll` of -1.
    ScrollLeft,
    /// Sends the item a horizontal `Scroll` of +1.
    ScrollRight,
    /// Any other name; kept so it round-trips, but the adapter only logs it as unrecognised.
    Other(String),
}

impl SystrayActionName {
    /// The action called `name`, or `Other` when it is not one of the named ones.
    #[must_use]
    pub fn parse_str(name: &str) -> Self {
        match name {
            "Primary" => Self::Primary,
            "ContextMenu" => Self::ContextMenu,
            "Menu" => Self::Menu,
            "Activate" => Self::Activate,
            "SecondaryActivate" => Self::SecondaryActivate,
            "ScrollUp" => Self::ScrollUp,
            "ScrollDown" => Self::ScrollDown,
            "ScrollLeft" => Self::ScrollLeft,
            "ScrollRight" => Self::ScrollRight,
            other => Self::Other(other.to_string()),
        }
    }

    /// The action's bare name.
    #[must_use]
    pub const fn as_str(&self) -> &str {
        match self {
            Self::Primary => "Primary",
            Self::ContextMenu => "ContextMenu",
            Self::Menu => "Menu",
            Self::Activate => "Activate",
            Self::SecondaryActivate => "SecondaryActivate",
            Self::ScrollUp => "ScrollUp",
            Self::ScrollDown => "ScrollDown",
            Self::ScrollLeft => "ScrollLeft",
            Self::ScrollRight => "ScrollRight",
            Self::Other(other) => other.as_str(),
        }
    }
}

impl From<&str> for SystrayActionName {
    fn from(name: &str) -> Self {
        Self::parse_str(name)
    }
}

impl From<String> for SystrayActionName {
    fn from(name: String) -> Self {
        Self::parse_str(&name)
    }
}

impl From<SystrayActionName> for String {
    fn from(action: SystrayActionName) -> Self {
        action.as_str().to_string()
    }
}

/// The kind of program a tray item belongs to.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "String", into = "String")]
pub enum SystrayCategory {
    /// An ordinary application.
    ApplicationStatus,
    /// A communication program.
    Communications,
    /// A system service.
    SystemServices,
    /// A piece of hardware.
    Hardware,
    /// A category this enum does not name; carries it as reported.
    Other(String),
}

impl SystrayCategory {
    /// The category called `category`, or `Other` when it is not one of the named ones.
    #[must_use]
    pub fn parse_str(category: &str) -> Self {
        match category {
            "ApplicationStatus" => Self::ApplicationStatus,
            "Communications" => Self::Communications,
            "SystemServices" => Self::SystemServices,
            "Hardware" => Self::Hardware,
            other => Self::Other(other.to_string()),
        }
    }

    #[must_use]
    pub(crate) const fn as_str(&self) -> &str {
        match self {
            Self::ApplicationStatus => "ApplicationStatus",
            Self::Communications => "Communications",
            Self::SystemServices => "SystemServices",
            Self::Hardware => "Hardware",
            Self::Other(other) => other.as_str(),
        }
    }
}

impl From<&str> for SystrayCategory {
    fn from(category: &str) -> Self {
        Self::parse_str(category)
    }
}

impl From<String> for SystrayCategory {
    fn from(category: String) -> Self {
        Self::parse_str(&category)
    }
}

impl From<SystrayCategory> for String {
    fn from(cat: SystrayCategory) -> Self {
        cat.as_str().to_string()
    }
}
