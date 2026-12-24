//! The parts a declared style is made of (values, font-relative lengths, `var()` declarations)
//! and the cascade value type they use.

use super::super::computed_style::ComputedStyle;
use super::declarations::InheritableKeywords;
use super::declared_length::DeclaredLength;
use super::declared_lengths::DeclaredLengths;
use super::grid_ends::GridEnds;
use std::collections::HashMap;

/// A rule's values as the plain property pipeline parsed them, with the CSS-wide keywords
/// (`inherit`, `initial`) it found on the five inheritable properties.
#[derive(Debug, Clone, Default)]
pub(crate) struct DeclaredValues {
    computed: ComputedStyle,
    keywords: InheritableKeywords,
}

impl DeclaredValues {
    /// The parsed `computed` style and the `keywords` found next to it.
    #[must_use]
    pub(crate) const fn new(computed: ComputedStyle, keywords: InheritableKeywords) -> Self {
        Self { computed, keywords }
    }

    /// Whether there is any value or CSS-wide keyword at all.
    #[must_use]
    pub(crate) fn declares_something(&self) -> bool {
        self.computed != ComputedStyle::default() || self.keywords.any()
    }

    pub(super) fn into_parts(self) -> (ComputedStyle, InheritableKeywords) {
        (self.computed, self.keywords)
    }
}

/// The declarations kept apart from the parsed values: `font-size` in a font-relative unit,
/// every other length in any unit, and the grid line ends.
#[derive(Debug, Clone, Default)]
pub(crate) struct SubDeclarations {
    font_size: Option<DeclaredLength>,
    lengths: DeclaredLengths,
    grid_ends: GridEnds,
}

impl SubDeclarations {
    /// `font-size`'s font-relative declaration, if any, and the declared lengths.
    #[must_use]
    pub(crate) fn new(font_size: Option<DeclaredLength>, lengths: DeclaredLengths) -> Self {
        Self {
            font_size,
            lengths,
            grid_ends: GridEnds::default(),
        }
    }

    /// Adds the declared grid line ends.
    #[must_use]
    pub(crate) const fn with_grid_ends(mut self, grid_ends: GridEnds) -> Self {
        self.grid_ends = grid_ends;
        self
    }

    pub(super) const fn into_parts(self) -> (Option<DeclaredLength>, DeclaredLengths, GridEnds) {
        (self.font_size, self.lengths, self.grid_ends)
    }
}

/// One declaration whose value uses `var()`: the property it names and its raw value text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VarUse {
    property: String,
    value: String,
}

impl VarUse {
    /// The declaration `property: value`.
    #[must_use]
    pub(crate) const fn new(property: String, value: String) -> Self {
        Self { property, value }
    }

    #[must_use]
    pub(crate) fn property(&self) -> &str {
        &self.property
    }

    #[must_use]
    pub(crate) fn value(&self) -> &str {
        &self.value
    }
}

/// A rule's `var()` data, which only means something against the element's inherited custom
/// properties: its own `--name: value` declarations, and the declarations that use `var(...)`,
/// in source order.
#[derive(Debug, Clone, Default)]
pub(crate) struct VarDeclarations {
    custom_properties: HashMap<String, String>,
    uses: Vec<VarUse>,
}

impl VarDeclarations {
    /// The rule's `custom_properties`, keyed by name, and its `var()` uses.
    #[must_use]
    pub(crate) const fn new(custom_properties: HashMap<String, String>, uses: Vec<VarUse>) -> Self {
        Self {
            custom_properties,
            uses,
        }
    }

    pub(super) fn into_parts(self) -> (HashMap<String, String>, Vec<VarUse>) {
        (self.custom_properties, self.uses)
    }
}

/// The four ways a cascaded value can resolve, per the CSS cascade's
/// defaulting rules: declared to a real value, explicitly reset via a
/// CSS-wide keyword, or simply not mentioned by any matching rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Cascade<T> {
    #[default]
    NotDeclared,
    Value(T),
    Inherit,
    Initial,
}

impl<T: Clone> Cascade<T> {
    /// Takes `later`'s state unless `later` never declared the property: a later rule's value or
    /// CSS-wide keyword replaces this one, a property it leaves out keeps this one.
    pub(crate) fn override_with(&mut self, later: &Self) {
        if !matches!(later, Self::NotDeclared) {
            self.clone_from(later);
        }
    }
}

/// A CSS-wide keyword (<https://drafts.csswg.org/css-cascade-5/#defaulting-keywords>)
/// detected in place of a property's normal value grammar.
///
/// Only `inherit` and `initial` are modeled: `unset` collapses to `inherit`
/// for the properties this renderer treats as inheritable (all four
/// naturally are, per spec), and `revert`/`revert-layer` have no earlier
/// origin or layer to roll back to in a two-layer, single-origin cascade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CssWideKeyword {
    Inherit,
    Initial,
}
