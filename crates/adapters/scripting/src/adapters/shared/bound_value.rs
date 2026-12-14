//! What both engines share when `ui.action.call` binds a value: the limits and the error.
use cranky_render::vdom::domain::{ScriptNumber, ScriptValue};

/// How deep a bound list or map can nest; a table that holds itself runs past it.
pub(in crate::adapters) const MAX_DEPTH: usize = 16;

/// Why a value cannot be bound to a call.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub(in crate::adapters) enum BindError {
    /// The value is of a kind that has no copy in the action, such as a function.
    #[error("a {0} cannot be bound to ui.action.call")]
    Unsupported(&'static str),
    /// The number is NaN or infinite.
    #[error("a bound number must be finite")]
    NotFinite,
    /// A key of a bound map is not a string.
    #[error("a bound map needs string keys")]
    KeyNotText,
    /// The value nests deeper than `MAX_DEPTH`, or holds itself.
    #[error("a bound value nests too deep, or holds itself")]
    TooDeep,
}

/// The bound number for `value`.
pub(in crate::adapters) fn number(value: f64) -> Result<ScriptValue, BindError> {
    ScriptNumber::new(value)
        .map(ScriptValue::Number)
        .ok_or(BindError::NotFinite)
}

/// `Ok` when a value at `depth` may nest further.
pub(in crate::adapters) const fn check_depth(depth: usize) -> Result<(), BindError> {
    if depth > MAX_DEPTH {
        return Err(BindError::TooDeep);
    }
    Ok(())
}
