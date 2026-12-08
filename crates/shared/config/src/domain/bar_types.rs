//! The closed vocabularies of a `[bar.<name>]` table and the values built from them.
use serde::Deserialize;

use super::bar_error::BarConfigError;

/// Name of a bar, the `<name>` of `[bar.<name>]`; a CLI argument, a protocol value and a key of
/// `signals.bars`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BarName(String);

impl BarName {
    /// The name of the bar a config without `[bar.*]` gets.
    #[must_use]
    pub fn main() -> Self {
        Self("main".to_string())
    }

    /// Wraps `name` when it is 1 to 32 characters of `[A-Za-z0-9_-]` starting with a letter or
    /// digit.
    ///
    /// # Errors
    ///
    /// Returns `BarConfigError::InvalidName` otherwise.
    pub fn new(name: &str) -> Result<Self, BarConfigError> {
        let allowed =
            |character: char| character.is_ascii_alphanumeric() || "_-".contains(character);
        let starts_well = name
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric());
        if starts_well && name.len() <= 32 && name.chars().all(allowed) {
            return Ok(Self(name.to_string()));
        }
        Err(BarConfigError::InvalidName {
            name: name.to_string(),
        })
    }

    /// The name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The screen edge a bar sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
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

/// Where a bar shorter than its edge sits along it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarAlign {
    /// At the start of the edge.
    Start,
    /// Centred; the default.
    #[default]
    Center,
    /// At the end of the edge.
    End,
}

/// The layer-shell layer a bar is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarLayer {
    /// Below everything.
    Background,
    /// Above the background, below windows.
    Bottom,
    /// Above windows; the default.
    #[default]
    Top,
    /// Above everything else.
    Overlay,
}

/// How a bar takes keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyboardMode {
    /// Never; the default.
    #[default]
    None,
    /// When the user focuses it.
    OnDemand,
    /// Takes every key while shown.
    Exclusive,
}

/// What closes a bar that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DismissTrigger {
    /// The Escape key.
    Escape,
    /// The bar losing keyboard focus.
    FocusLost,
}

/// Whether a bar reserves its space on the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Exclusivity {
    /// It reserves an exclusive zone; the default.
    #[default]
    Reserved,
    /// It overlaps what is below.
    Free,
}

/// Whether a bar is shown when cranky starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Visibility {
    /// Shown; the default.
    #[default]
    Shown,
    /// Hidden until a command or module shows it.
    Hidden,
}

/// The thickness of a bar, across its edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarSize {
    /// A fixed number of logical pixels, at least 1.
    Pixels(u32),
    /// Fit to the content.
    Auto,
}

impl BarSize {
    /// The thickness a bar gets when `size` is not set, in logical pixels.
    pub(crate) const fn default_pixels() -> u32 {
        30
    }
}

impl Default for BarSize {
    fn default() -> Self {
        Self::Pixels(Self::default_pixels())
    }
}

/// The extent of a bar along its edge.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum BarLength {
    /// The whole edge; the default.
    #[default]
    Fill,
    /// A fixed number of logical pixels, at least 1.
    Pixels(u32),
    /// A percentage of the output, 1 to 100.
    Percent(f32),
}

/// Output-name patterns a bar is limited to: globs, `!` negating; never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorPatterns(Vec<String>);

impl MonitorPatterns {
    /// Wraps `patterns`, or `None` when the list is empty.
    #[must_use]
    pub fn new(patterns: Vec<String>) -> Option<Self> {
        if patterns.is_empty() {
            None
        } else {
            Some(Self(patterns))
        }
    }

    /// The patterns as written.
    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}
