//! Value types the config domain is built from: fonts, borders, offsets, alignment, rendering
//! mode and scripting engine selection.
use serde::Deserialize;
use std::time::Duration;

/// Font family name handed to the text measurer and the canvas when shaping text.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FontFamily(String);

impl FontFamily {
    /// Wraps a family name as written; it is not checked against the installed fonts here.
    #[must_use]
    pub const fn new(family: String) -> Self {
        Self(family)
    }

    /// The family name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Font size in logical pixels, scaled by the monitor scale and handed to the text measurer and
/// the canvas when shaping text.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct FontSize(f32);

impl FontSize {
    /// Wraps a size as given; no range check is applied.
    #[must_use]
    pub const fn new(size: f32) -> Self {
        Self(size)
    }

    /// The size in logical pixels.
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }
}

/// A font weight from 1 to 1000, where 400 is normal and 700 is bold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontWeight(u16);

impl FontWeight {
    /// The weight of text whose style names none.
    pub const NORMAL: Self = Self(400);
    /// The weight `bold` stands for.
    pub const BOLD: Self = Self(700);

    /// Wraps a weight, or `None` outside 1 to 1000.
    #[must_use]
    pub const fn new(weight: u16) -> Option<Self> {
        match weight {
            1..=1000 => Some(Self(weight)),
            _ => None,
        }
    }

    /// The weight as a number.
    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }
}

/// The width of a border in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderSize(f32);

impl BorderSize {
    /// Wraps a border width in logical pixels.
    #[must_use]
    pub const fn new(size: f32) -> Self {
        Self(size)
    }

    /// The width in logical pixels.
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }
}

/// The corner radius of a border in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct BorderRadius(f32);

impl BorderRadius {
    /// Wraps a corner radius in logical pixels.
    #[must_use]
    pub const fn new(radius: f32) -> Self {
        Self(radius)
    }

    /// The radius in logical pixels.
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }
}

/// A margin on one side of the bar in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
pub struct MarginOffset(i32);

impl MarginOffset {
    /// Wraps a margin in logical pixels.
    #[must_use]
    pub const fn new(offset: i32) -> Self {
        Self(offset)
    }

    /// The margin in logical pixels.
    #[must_use]
    pub const fn value(self) -> i32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct PaddingOffset(u32);

impl PaddingOffset {
    #[must_use]
    pub(crate) const fn new(offset: u32) -> Self {
        Self(offset)
    }
}

/// How the bar paces its frames, from the `[rendering]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderingMode {
    /// A frame per compositor callback, at most `fps_limit` a second when there is a limit.
    Immediate {
        /// The most frames a second, if capped.
        fps_limit: Option<u32>,
    },
    /// Frames batched over a duration.
    Timebased {
        /// The batch length in milliseconds.
        duration_ms: u64,
    },
}

impl Default for RenderingMode {
    fn default() -> Self {
        Self::Timebased { duration_ms: 100 }
    }
}

impl RenderingMode {
    #[must_use]
    pub(crate) const fn new_immediate(fps_limit: Option<u32>) -> Self {
        Self::Immediate { fps_limit }
    }

    /// The shortest time between two frames of an animation: `1 / fps_limit` for an immediate
    /// mode with a limit, none for an immediate mode without one and for a time-based mode.
    #[must_use]
    pub const fn min_step_interval(&self) -> Option<Duration> {
        match self {
            Self::Immediate {
                fps_limit: Some(limit),
            } => Duration::from_secs(1).checked_div(*limit),
            Self::Immediate { .. } | Self::Timebased { .. } => None,
        }
    }

    #[must_use]
    pub(crate) const fn new_timebased(duration_ms: u64) -> Self {
        Self::Timebased { duration_ms }
    }
}

/// Name of a scripting engine as written in a module's `engine` key, such as `lua` or `rhai`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EngineId(String);

impl EngineId {
    /// Wraps an engine name as written.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The engine name as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for EngineId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A script file extension, such as `lua` or `rhai`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileExtension(String);

impl FileExtension {
    /// Wraps an extension as given.
    #[must_use]
    pub fn new(ext: impl Into<String>) -> Self {
        Self(ext.into())
    }

    /// The extension as given.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for FileExtension {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Which scripting engine runs a module's script.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum EngineSelection {
    /// No `engine` key: try Lua first, then Rhai.
    #[default]
    Auto,
    /// The `engine` key pins this engine; no other is tried.
    Explicit(EngineId),
}

impl EngineSelection {
    /// The pinned engine, or `None` when the engine is chosen automatically.
    #[must_use]
    pub const fn as_explicit(&self) -> Option<&EngineId> {
        match self {
            Self::Explicit(id) => Some(id),
            Self::Auto => None,
        }
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl EngineSelection {
        /// True when no engine was pinned, so Lua and then Rhai are tried.
        #[must_use]
        pub const fn is_auto(&self) -> bool {
            matches!(self, Self::Auto)
        }
    }
}
