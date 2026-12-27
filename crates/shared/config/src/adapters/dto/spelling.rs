//! The two spellings of a surface's table, `[surface.<name>]` and the deprecated `[bar.<name>]`,
//! and what tells them apart: how errors name them, which keys are theirs and their defaults.
use crate::domain::{BarConfigError, Exclusivity};

/// Which table a surface was written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Spelling {
    /// `[bar.<name>]`: `edge`, `size`, `length` and `align`.
    Bar,
    /// `[surface.<name>]`: `anchor`, `width`, `height` and, at a corner, `edge`.
    Surface,
}

impl Spelling {
    /// What the errors of the table called `name` name it by.
    pub(super) fn label(self, name: &str) -> String {
        match self {
            Self::Bar => name.to_string(),
            Self::Surface => format!("surface \"{name}\""),
        }
    }

    /// Whether the table reserves space when `exclusive` is left unset.
    pub(super) const fn default_exclusivity(self) -> Exclusivity {
        match self {
            Self::Bar => Exclusivity::Reserved,
            Self::Surface => Exclusivity::Free,
        }
    }

    /// Records each of `keys` that is set and belongs to the other spelling.
    pub(super) fn refuse_foreign<const N: usize>(
        self,
        (label, keys): (&str, [(&'static str, Self, bool); N]),
        errors: &mut Vec<BarConfigError>,
    ) {
        let foreign = keys
            .into_iter()
            .filter(|(_, owner, set)| *set && *owner != self);
        errors.extend(foreign.map(|(key, owner, _)| BarConfigError::ForeignKey {
            bar: label.to_string(),
            key,
            table: owner.table(),
        }));
    }

    /// The name of the table.
    const fn table(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Surface => "surface",
        }
    }
}
