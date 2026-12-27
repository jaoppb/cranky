//! How a bar moves when it is shown and hidden: the `[animation]` tables, read from the options
//! the layers of the configuration merged key by key.
use std::time::Duration;

use cranky_primitives::{DynamicValue, Edge, ModuleOptions};
use thiserror::Error;

use super::easing::Easing;

/// The longest transition `duration_ms` allows.
const MAX_DURATION_MS: u32 = 5000;

/// The keys an animation table may hold.
const KEYS: [&str; 4] = ["kind", "duration_ms", "easing", "direction"];

/// A way an animation table is invalid.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum AnimationError {
    /// A key other than `kind`, `duration_ms` or `easing`.
    #[error("unknown animation key \"{key}\"; expected kind, duration_ms, easing or direction")]
    UnknownKey {
        /// The key as written.
        key: String,
    },
    /// `kind` is none of `"slide"`, `"fade"`, `"slide_fade"` and `"none"`.
    #[error(
        "unknown animation kind {value}; expected \"slide\", \"fade\", \"slide_fade\" or \"none\""
    )]
    UnknownKind {
        /// What `kind` was set to, as written.
        value: String,
    },
    /// `direction` is not the name of an edge.
    #[error(
        "unknown animation direction {value}; expected \"top\", \"right\", \"bottom\" or \"left\""
    )]
    UnknownDirection {
        /// The value as written.
        value: String,
    },
    /// `duration_ms` is not a whole number from 0 to 5000.
    #[error("animation duration_ms must be a whole number from 0 to 5000, not {value}")]
    DurationOutOfRange {
        /// What `duration_ms` was set to, as written.
        value: String,
    },
    /// `easing` is not a named curve or a well-formed `cubic_bezier(...)`.
    #[error(
        "unknown easing {value}; expected linear, ease_in, ease_out, ease_in_out or cubic_bezier(x1, y1, x2, y2)"
    )]
    UnknownEasing {
        /// What `easing` was set to, as written.
        value: String,
    },
    /// A `cubic_bezier` with an x value outside 0 to 1.
    #[error("cubic_bezier x values must be from 0 to 1, not {value}")]
    BezierOutOfRange {
        /// The easing as written.
        value: String,
    },
}

/// What moves when a bar is shown or hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnimationKind {
    /// Nothing moves: the bar appears and disappears at once.
    #[default]
    None,
    /// The bar slides through its own edge.
    Slide,
    /// The bar fades in place.
    Fade,
    /// The bar slides through its own edge while it fades.
    SlideFade,
}

impl AnimationKind {
    /// Whether the bar moves through its edge.
    #[must_use]
    pub const fn slides(self) -> bool {
        matches!(self, Self::Slide | Self::SlideFade)
    }

    /// Whether the bar's opacity changes.
    #[must_use]
    pub const fn fades(self) -> bool {
        matches!(self, Self::Fade | Self::SlideFade)
    }
}

/// One resolved animation: its kind, how long it runs and how it eases.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AnimationConfig {
    kind: AnimationKind,
    duration_ms: u32,
    easing: Easing,
    direction: Option<Edge>,
}

impl AnimationConfig {
    /// The animation `options` describe, every missing key at its default (`kind = "none"`,
    /// 180 ms, `ease_out`).
    ///
    /// # Errors
    ///
    /// The first key that is unknown or has a value out of range.
    pub fn from_options(options: &ModuleOptions) -> Result<Self, AnimationError> {
        if let Some(key) = options.keys().find(|key| !KEYS.contains(&key.as_str())) {
            return Err(AnimationError::UnknownKey { key: key.clone() });
        }
        Ok(Self {
            kind: options
                .get("kind")
                .map_or(Ok(AnimationKind::None), kind_of)?,
            duration_ms: options.get("duration_ms").map_or(Ok(180), duration_of)?,
            easing: options
                .get("easing")
                .map_or(Ok(Easing::EaseOut), Easing::from_value)?,
            direction: options.get("direction").map(direction_of).transpose()?,
        })
    }

    /// What changes when the bar is shown or hidden.
    #[must_use]
    pub const fn kind(&self) -> AnimationKind {
        self.kind
    }

    /// Whether showing and hiding the bar makes a transition: the kind is not `none` and the
    /// duration is not 0.
    #[must_use]
    pub const fn is_animated(&self) -> bool {
        !matches!(self.kind, AnimationKind::None) && self.duration_ms > 0
    }

    /// How long a full transition takes.
    #[must_use]
    pub fn duration(&self) -> Duration {
        Duration::from_millis(u64::from(self.duration_ms))
    }

    /// The curve the transition follows.
    #[must_use]
    pub const fn easing(&self) -> Easing {
        self.easing
    }

    /// The edge a slide leaves through, when `direction` names one; else the surface's own.
    #[must_use]
    pub const fn direction(&self) -> Option<Edge> {
        self.direction
    }
}

fn direction_of(value: &DynamicValue) -> Result<Edge, AnimationError> {
    let edges = [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left];
    edges
        .into_iter()
        .find(|edge| matches!(value, DynamicValue::String(text) if text == edge.as_str()))
        .ok_or_else(|| AnimationError::UnknownDirection {
            value: written(value),
        })
}

fn kind_of(value: &DynamicValue) -> Result<AnimationKind, AnimationError> {
    match value {
        DynamicValue::String(text) if text == "slide" => Ok(AnimationKind::Slide),
        DynamicValue::String(text) if text == "fade" => Ok(AnimationKind::Fade),
        DynamicValue::String(text) if text == "slide_fade" => Ok(AnimationKind::SlideFade),
        DynamicValue::String(text) if text == "none" => Ok(AnimationKind::None),
        other => Err(AnimationError::UnknownKind {
            value: written(other),
        }),
    }
}

fn duration_of(value: &DynamicValue) -> Result<u32, AnimationError> {
    let DynamicValue::Number(number) = value else {
        return Err(AnimationError::DurationOutOfRange {
            value: written(value),
        });
    };
    number
        .to_string()
        .parse::<u32>()
        .ok()
        .filter(|millis| *millis <= MAX_DURATION_MS)
        .ok_or_else(|| AnimationError::DurationOutOfRange {
            value: number.to_string(),
        })
}

/// `value` as it reads in the file.
pub(super) fn written(value: &DynamicValue) -> String {
    match value {
        DynamicValue::String(text) => format!("\"{text}\""),
        DynamicValue::Number(number) => number.to_string(),
        other => format!("{other:?}"),
    }
}
