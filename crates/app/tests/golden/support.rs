//! The error of the golden tests.

use std::fmt::Display;

/// What a step of the harness gives: the value, or a message saying what went wrong.
pub(crate) type Outcome<T = ()> = Result<T, String>;

/// Prefixes an error with `what` was being done.
pub(crate) fn because<E: Display>(what: impl Display) -> impl FnOnce(E) -> String {
    move |error| format!("{what}: {error}")
}
