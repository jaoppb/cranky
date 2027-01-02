//! Range-checked style values: flex factors, lengths, opacity and progress.

use super::errors::StylingError;
use cranky_config::domain::FontWeight;
use serde::{Deserialize, Serialize};

/// A declared `font-weight`: a number, or one taken relative to the parent's when the style is
/// resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StyleWeight {
    Absolute(FontWeight),
    Bolder,
    Lighter,
}

impl StyleWeight {
    /// This weight as a number for an element whose parent has `parent`, `bolder` and `lighter`
    /// stepping as the table of CSS Fonts 4 does.
    #[must_use]
    pub(crate) fn against(self, parent: Option<FontWeight>) -> Self {
        let parent = parent.unwrap_or(FontWeight::NORMAL);
        let number = match (self, parent.value()) {
            (Self::Absolute(weight), _) => return Self::Absolute(weight),
            (Self::Bolder, ..350) | (Self::Lighter, 550..750) => 400,
            (Self::Bolder, 350..550) | (Self::Lighter, 750..) => 700,
            (Self::Bolder, 550..900) => 900,
            (Self::Lighter, 100..550) => 100,
            (Self::Bolder | Self::Lighter, unchanged) => unchanged,
        };
        Self::Absolute(FontWeight::new(number).unwrap_or(parent))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct FlexGrow(f32);

impl FlexGrow {
    /// Creates a new `FlexGrow` value >= 0.0.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidFlexValue` if `value` is NaN or negative.
    pub(crate) fn new(value: f32) -> Result<Self, StylingError> {
        if value.is_nan() || value < 0.0 {
            return Err(StylingError::InvalidFlexValue(format!(
                "flex-grow cannot be negative or NaN, got {value}"
            )));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub(crate) const fn value(self) -> f32 {
        self.0
    }
}

impl<'de> Deserialize<'de> for FlexGrow {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let grow = f32::deserialize(deserializer)?;
        Self::new(grow).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct FlexShrink(f32);

impl FlexShrink {
    /// Creates a new `FlexShrink` value >= 0.0.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidFlexValue` if `value` is NaN or negative.
    pub(crate) fn new(value: f32) -> Result<Self, StylingError> {
        if value.is_nan() || value < 0.0 {
            return Err(StylingError::InvalidFlexValue(format!(
                "flex-shrink cannot be negative or NaN, got {value}"
            )));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub(crate) const fn value(self) -> f32 {
        self.0
    }
}

impl<'de> Deserialize<'de> for FlexShrink {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let shrink = f32::deserialize(deserializer)?;
        Self::new(shrink).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) enum CssLength {
    #[serde(rename = "Px")]
    Pixels(f32),
    Percent(f32),
    Auto,
    /// A `calc()` expression mixing a percentage with an absolute offset —
    /// `calc(<percent>% + <px>px)` after every other unit (`em`/`rem`/plain
    /// numbers) has already been folded into `px` at style-cascade time.
    /// Unlike `Pixels`/`Percent`, this can't collapse to a single number without
    /// knowing the containing block's size, so the layout engine resolves it
    /// in a second layout pass rather than at style time.
    Calc {
        percent: f32,
        px: f32,
    },
}

impl CssLength {
    /// Creates a pixel length value.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidLength` if `pixels` is NaN or negative.
    pub(crate) fn px(pixels: f32) -> Result<Self, StylingError> {
        if pixels.is_nan() || pixels < 0.0 {
            return Err(StylingError::InvalidLength(format!(
                "Length cannot be negative or NaN, got {pixels}"
            )));
        }
        Ok(Self::Pixels(pixels))
    }

    /// Creates a percentage length value.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidLength` if `percentage` is NaN or negative.
    pub(crate) fn percent(percentage: f32) -> Result<Self, StylingError> {
        if percentage.is_nan() || percentage < 0.0 {
            return Err(StylingError::InvalidLength(format!(
                "Percentage cannot be negative or NaN, got {percentage}"
            )));
        }
        Ok(Self::Percent(percentage))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct Opacity(f32);

impl Opacity {
    /// Creates a new `Opacity` between 0.0 and 1.0.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidOpacity` if `value` is NaN or not in 0.0..=1.0.
    pub(crate) fn new(value: f32) -> Result<Self, StylingError> {
        if value.is_nan() || !(0.0..=1.0).contains(&value) {
            return Err(StylingError::InvalidOpacity(format!("{value}")));
        }
        Ok(Self(value))
    }
}

impl<'de> Deserialize<'de> for Opacity {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let opacity = f32::deserialize(deserializer)?;
        Self::new(opacity).map_err(serde::de::Error::custom)
    }
}

/// How a picture is fitted into its box, as CSS `object-fit` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ObjectFit {
    /// Stretches the picture over the whole box; the default.
    #[default]
    Fill,
    /// Scales the picture to fit entirely inside the box, keeping its aspect ratio.
    Contain,
    /// Scales the picture to cover the whole box, keeping its aspect ratio and cropping.
    Cover,
    /// Draws the picture at its own size.
    None,
    /// Draws the picture at its own size, or as `Contain` when that is larger than the box.
    ScaleDown,
}

impl ObjectFit {
    /// The fit `keyword` names (trimmed, in any case), or `None` for any other text.
    #[must_use]
    pub(crate) fn from_keyword(keyword: &str) -> Option<Self> {
        match keyword.trim().to_ascii_lowercase().as_str() {
            "fill" => Some(Self::Fill),
            "contain" => Some(Self::Contain),
            "cover" => Some(Self::Cover),
            "none" => Some(Self::None),
            "scale-down" => Some(Self::ScaleDown),
            _ => None,
        }
    }
}

/// What a box does with content taller than itself, as CSS `overflow-y` says; either way it
/// paints nothing outside its content box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OverflowY {
    /// The content scrolls; `scroll` and `auto` both say so.
    Scroll,
    /// The content is clipped and never moves.
    Hidden,
}

/// How full a progress element is, as a fraction within `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Default)]
pub struct ProgressValue(f32);

impl ProgressValue {
    /// Creates a new `ProgressValue` between 0.0 and 1.0.
    ///
    /// # Errors
    ///
    /// Returns `StylingError::InvalidProgressValue` if `value` is NaN or not in 0.0..=1.0.
    pub fn new(value: f32) -> Result<Self, StylingError> {
        if value.is_nan() || !(0.0..=1.0).contains(&value) {
            return Err(StylingError::InvalidProgressValue(format!("{value}")));
        }
        Ok(Self(value))
    }

    /// The value as a number.
    #[must_use]
    pub const fn value(self) -> f32 {
        self.0
    }
}

impl<'de> Deserialize<'de> for ProgressValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let progress = f32::deserialize(deserializer)?;
        Self::new(progress).map_err(serde::de::Error::custom)
    }
}

/// The direction a progress element fills in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    /// Fills from the left edge rightwards; the default.
    #[default]
    Horizontal,
    /// Fills from the bottom edge upwards.
    Vertical,
}

impl Orientation {
    /// The orientation `name` names in any case. A name that is neither `horizontal` nor
    /// `vertical` is the default, horizontal, with a logged warning naming it.
    #[must_use]
    pub fn parse_lenient(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            "horizontal" => Self::Horizontal,
            "vertical" => Self::Vertical,
            _ => {
                log_orientation_unknown(name);
                Self::Horizontal
            }
        }
    }
}

impl<'de> Deserialize<'de> for Orientation {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let name = String::deserialize(deserializer)?;
        Ok(Self::parse_lenient(&name))
    }
}

/// Logs the unknown orientation `name` that fell back to horizontal.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_orientation_unknown(name: &str) {
    tracing::warn!("Unknown orientation {name:?} treated as horizontal");
}

/// Whether a text wraps at the width of its box: the `white-space` values this renderer knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WhiteSpace {
    /// Lines break only at the text's own newlines.
    #[default]
    Pre,
    /// Lines also break where the box is full; newlines are kept.
    PreWrap,
}

#[cfg(test)]
mod flex_tests {
    use super::*;

    #[test]
    fn test_flex_vos_validation() {
        let grow_accepted = [0.0, 1.5, -1.0, f32::NAN].map(|grow| FlexGrow::new(grow).is_ok());
        assert_eq!(grow_accepted, [true, true, false, false]);

        let shrink_accepted =
            [0.0, 2.0, -0.5, f32::NAN].map(|shrink| FlexShrink::new(shrink).is_ok());
        assert_eq!(shrink_accepted, [true, true, false, false]);
    }
}

#[cfg(test)]
mod object_fit_tests {
    use super::*;

    #[test]
    fn test_object_fit_keywords() {
        let read = ["fill", "contain", "cover", "none", "scale-down"].map(ObjectFit::from_keyword);
        assert_eq!(
            read,
            [
                Some(ObjectFit::Fill),
                Some(ObjectFit::Contain),
                Some(ObjectFit::Cover),
                Some(ObjectFit::None),
                Some(ObjectFit::ScaleDown)
            ]
        );
    }

    #[test]
    fn test_object_fit_ignores_case_and_whitespace() {
        assert_eq!(ObjectFit::from_keyword("  CoVer "), Some(ObjectFit::Cover));
    }

    #[test]
    fn test_object_fit_rejects_unknown_keywords() {
        assert_eq!(ObjectFit::from_keyword("stretch"), None);
        assert_eq!(ObjectFit::from_keyword(""), None);
    }
}

#[cfg(test)]
mod opacity_tests {
    use super::*;

    #[test]
    fn test_opacity_validation() {
        assert!(Opacity::new(0.0).is_ok());
        assert!(Opacity::new(0.5).is_ok());
        assert!(Opacity::new(1.0).is_ok());
        assert!(Opacity::new(-0.1).is_err());
        assert!(Opacity::new(1.1).is_err());
        assert!(Opacity::new(f32::NAN).is_err());
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    #[test]
    fn test_progress_value_validation() {
        assert!(ProgressValue::new(0.0).is_ok());
        assert!(ProgressValue::new(0.5).is_ok());
        assert!(ProgressValue::new(1.0).is_ok());
        assert!(ProgressValue::new(-0.01).is_err());
        assert!(ProgressValue::new(1.01).is_err());
        assert!(ProgressValue::new(f32::NAN).is_err());

        let from_pct = ProgressValue::from_percentage(75.0).unwrap();
        assert!((from_pct.value() - 0.75).abs() < f32::EPSILON);
    }
}

#[cfg(test)]
mod orientation_tests {
    use super::*;

    #[test]
    fn test_orientation_is_read_in_any_case() {
        let read = [
            "vertical",
            "Vertical",
            "VERTICAL",
            "horizontal",
            "Horizontal",
        ]
        .map(Orientation::parse_lenient);
        assert_eq!(
            read,
            [
                Orientation::Vertical,
                Orientation::Vertical,
                Orientation::Vertical,
                Orientation::Horizontal,
                Orientation::Horizontal
            ]
        );
    }

    #[test]
    fn test_an_unknown_orientation_is_horizontal() {
        assert_eq!(
            Orientation::parse_lenient("diagonal"),
            Orientation::Horizontal
        );
        assert_eq!(Orientation::parse_lenient(""), Orientation::Horizontal);
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl Opacity {
        #[must_use]
        pub(crate) const fn value(self) -> f32 {
            self.0
        }
    }

    impl ProgressValue {
        pub(crate) fn from_percentage(pct: f32) -> Result<Self, StylingError> {
            Self::new(pct / 100.0)
        }
    }
}
