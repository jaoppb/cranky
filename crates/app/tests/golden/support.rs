//! The error of the golden tests, the mode they run in and the paths they read and write.

use std::fmt::Display;
use std::path::PathBuf;

/// What a step of the harness gives: the value, or a message saying what went wrong.
pub(crate) type Outcome<T = ()> = Result<T, String>;

/// Prefixes an error with `what` was being done.
pub(crate) fn because<E: Display>(what: impl Display) -> impl FnOnce(E) -> String {
    move |error| format!("{what}: {error}")
}

/// What the run does with the images, set by `CRANKY_GOLDEN` for the two recipes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Compare with the references.
    Check,
    /// Accept the images as the references, then compare.
    Update,
    /// Write the gallery.
    Gallery,
}

impl Mode {
    /// The mode `CRANKY_GOLDEN` names, comparing when it is unset.
    pub(crate) fn from_env() -> Outcome<Self> {
        match std::env::var("CRANKY_GOLDEN").ok().as_deref() {
            None | Some("") => Ok(Self::Check),
            Some("update") => Ok(Self::Update),
            Some("gallery") => Ok(Self::Gallery),
            Some(other) => Err(format!(
                "CRANKY_GOLDEN is `{other}`; it takes `update` or `gallery`"
            )),
        }
    }
}

/// The committed reference images.
pub(crate) fn references_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/references")
}

/// The workspace's `target/` folder, where actual, diff and gallery images go.
pub(crate) fn target_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target")
}
