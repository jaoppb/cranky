//! The content variant of a bar: which of its content rules an output matches.
use std::fmt;

use serde::{Deserialize, Serialize};

use super::bar::BarName;
use super::ids::{ModuleInstanceId, ModuleName};
use super::layout::ModuleKey;

/// The set of a bar's content rules that match one output, as the sorted positions (from 0) of
/// those rules among the bar's rules; the default is the variant no content rule matches.
///
/// Outputs of one variant share one set of module instances.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ContentVariant(Vec<usize>);

impl ContentVariant {
    /// The variant no content rule matches.
    #[must_use]
    pub const fn none() -> Self {
        Self(Vec::new())
    }

    /// The variant of the rules at `positions` (from 0), in any order and without repeats.
    #[must_use]
    pub fn new(mut positions: Vec<usize>) -> Self {
        positions.sort_unstable();
        positions.dedup();
        Self(positions)
    }

    /// The positions (from 0) of the content rules that make this variant.
    #[must_use]
    pub fn positions(&self) -> &[usize] {
        &self.0
    }

    /// Whether no content rule matches, which is every output of a bar without content rules.
    #[must_use]
    pub const fn is_default(&self) -> bool {
        self.0.is_empty()
    }
}

/// Prints nothing for the default variant, else the rules numbered from 1 in brackets: `[2]`,
/// `[1,3]`.
impl fmt::Display for ContentVariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return Ok(());
        }
        let numbers: Vec<String> = self
            .0
            .iter()
            .map(|position| position.saturating_add(1).to_string())
            .collect();
        write!(f, "[{}]", numbers.join(","))
    }
}

/// One content variant of one bar: where every module of the variant, and every module it
/// embeds, is keyed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BarVariant {
    bar: BarName,
    variant: ContentVariant,
}

impl BarVariant {
    /// The variant `variant` of the bar `bar`.
    #[must_use]
    pub const fn new(bar: BarName, variant: ContentVariant) -> Self {
        Self { bar, variant }
    }

    /// The only variant of the bar `bar`, when it has no content rule.
    #[must_use]
    pub const fn of_bar(bar: BarName) -> Self {
        Self::new(bar, ContentVariant::none())
    }

    /// The bar.
    #[must_use]
    pub const fn bar(&self) -> &BarName {
        &self.bar
    }

    /// The content variant of the bar.
    #[must_use]
    pub const fn variant(&self) -> &ContentVariant {
        &self.variant
    }

    /// The key of the module `name`, with the instance `instance_id` when one is embedded, in
    /// this variant.
    #[must_use]
    pub fn key(&self, name: ModuleName, instance_id: Option<ModuleInstanceId>) -> ModuleKey {
        ModuleKey::new(self.bar.clone(), name, instance_id).in_variant(self.variant.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::ContentVariant;

    #[test]
    fn the_default_variant_prints_nothing() {
        assert!(ContentVariant::default().is_default());
        assert_eq!(ContentVariant::default().to_string(), "");
    }

    #[test]
    fn rules_print_from_one_sorted_and_deduplicated() {
        assert_eq!(ContentVariant::new(vec![1]).to_string(), "[2]");
        assert_eq!(ContentVariant::new(vec![2, 0, 2]).to_string(), "[1,3]");
        assert_eq!(ContentVariant::new(vec![2, 0]).positions(), &[0, 2]);
    }
}
