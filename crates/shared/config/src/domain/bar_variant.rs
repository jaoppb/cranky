//! The content variants of a bar: the groups of its outputs that its content rules tell apart.
use cranky_primitives::ContentVariant;

use super::bar::BarConfig;
use super::bar_types::{MonitorPatterns, accepts_output};

/// The `monitors` of the content rules of a bar, by their place among all its rules.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ContentRules(Vec<(usize, Option<MonitorPatterns>)>);

impl ContentRules {
    /// The content rules of `bar`.
    fn from_bar(bar: &BarConfig) -> Self {
        Self(
            bar.rules()
                .iter()
                .enumerate()
                .filter(|(_, rule)| rule.is_content())
                .map(|(position, rule)| (position, rule.monitors().cloned()))
                .collect(),
        )
    }

    /// The variant of the output `output`: the rules that accept it.
    fn variant_of(&self, output: &str) -> ContentVariant {
        let matching = self
            .0
            .iter()
            .filter(|(_, monitors)| accepts_output(monitors.as_ref(), output))
            .map(|(position, _)| *position)
            .collect();
        ContentVariant::new(matching)
    }
}

/// The outputs one content variant of a bar runs on: those its own `monitors` accept and whose
/// content rules are exactly the variant's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantOutputs {
    bar: Option<MonitorPatterns>,
    rules: ContentRules,
    variant: ContentVariant,
}

impl VariantOutputs {
    /// The outputs `monitors` accepts, for a bar without content rules.
    #[must_use]
    pub const fn of_bar(monitors: Option<MonitorPatterns>) -> Self {
        Self {
            bar: monitors,
            rules: ContentRules(Vec::new()),
            variant: ContentVariant::none(),
        }
    }

    /// Whether the output `output` runs this variant.
    #[must_use]
    pub fn accepts(&self, output: &str) -> bool {
        accepts_output(self.bar.as_ref(), output) && self.rules.variant_of(output) == self.variant
    }

    /// The variant these outputs run.
    #[must_use]
    pub const fn variant(&self) -> &ContentVariant {
        &self.variant
    }
}

impl BarConfig {
    /// Whether any rule of this bar sets content, so that its outputs may differ in what they
    /// run.
    #[must_use]
    pub fn has_content_rules(&self) -> bool {
        self.rules()
            .iter()
            .any(super::bar_rule::BarRule::is_content)
    }

    /// The content variant of the output `output`: the content rules whose `monitors` accept it.
    #[must_use]
    pub fn content_variant(&self, output: &str) -> ContentVariant {
        ContentRules::from_bar(self).variant_of(output)
    }

    /// This bar with the content of the rules of `variant` laid over its own, in file order. Its
    /// rules and the keys of its surface are untouched.
    #[must_use]
    pub fn in_variant(&self, variant: &ContentVariant) -> Self {
        variant
            .positions()
            .iter()
            .filter_map(|position| self.rules().get(*position))
            .fold(self.clone(), |bar, rule| {
                rule.overrides().apply_content(bar)
            })
    }

    /// The outputs that run `variant` of this bar.
    #[must_use]
    pub fn outputs_of(&self, variant: &ContentVariant) -> VariantOutputs {
        VariantOutputs {
            bar: self.monitors().cloned(),
            rules: ContentRules::from_bar(self),
            variant: variant.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use cranky_primitives::{ContentVariant, DynamicValue, ModuleOptions};

    use super::*;
    use crate::domain::{BarOverrides, BarRule};

    fn patterns(list: &[&str]) -> Option<MonitorPatterns> {
        MonitorPatterns::new(list.iter().map(|pattern| (*pattern).to_string()).collect())
    }

    fn options(pairs: Vec<(&str, DynamicValue)>) -> ModuleOptions {
        ModuleOptions::new(
            pairs
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    fn content_rule(monitors: &[&str], overrides: BarOverrides) -> BarRule {
        BarRule::new(patterns(monitors), None, overrides).expect("a condition")
    }

    fn array(items: &[&str]) -> DynamicValue {
        DynamicValue::from(
            items
                .iter()
                .map(|item| DynamicValue::from(*item))
                .collect::<Vec<_>>(),
        )
    }

    /// Rule 0 (DP-*) and rule 2 (DP-1) set content; rule 1 sets only the surface.
    fn bar() -> BarConfig {
        let first = BarOverrides::default().with_options(options(vec![("left", array(&["a"]))]));
        let surface = BarOverrides::default().with_size(crate::domain::BarSize::Pixels(9));
        let second = BarOverrides::default().with_modules(BTreeMap::from([(
            "clock".to_string(),
            options(vec![("format", "x".into())]),
        )]));
        BarConfig::default().with_rules(vec![
            content_rule(&["DP-*"], first),
            content_rule(&["eDP-1"], surface),
            content_rule(&["DP-1"], second),
        ])
    }

    #[test]
    fn an_output_takes_the_variant_of_the_content_rules_that_accept_it() {
        let bar = bar();
        assert_eq!(bar.content_variant("eDP-1"), ContentVariant::none());
        assert_eq!(bar.content_variant("DP-2"), ContentVariant::new(vec![0]));
        assert_eq!(bar.content_variant("DP-1"), ContentVariant::new(vec![0, 2]));
        assert!(bar.has_content_rules());
        assert!(!BarConfig::default().has_content_rules());
    }

    #[test]
    fn a_variant_lays_its_rules_content_in_file_order_key_by_key() {
        let bar = bar().with_options(options(vec![
            ("left", array(&["old"])),
            ("keep", "yes".into()),
        ]));
        let variant = bar.in_variant(&ContentVariant::new(vec![0, 2]));

        assert_eq!(variant.options().get("left"), Some(&array(&["a"])));
        assert_eq!(variant.options().get("keep"), Some(&"yes".into()));
        assert!(
            variant
                .module_options("clock")
                .unwrap()
                .get("format")
                .is_some()
        );
        assert!(
            bar.in_variant(&ContentVariant::none())
                .module_options("clock")
                .is_none()
        );
        assert_eq!(variant.rules(), bar.rules());
    }

    #[test]
    fn the_outputs_of_a_variant_exclude_other_variants_and_outputs_the_bar_refuses() {
        let bar = bar().with_monitors(patterns(&["DP-*", "eDP-1", "!DP-3"]));
        let both = bar.outputs_of(&ContentVariant::new(vec![0, 2]));
        let first = bar.outputs_of(&ContentVariant::new(vec![0]));

        assert!(both.accepts("DP-1"));
        assert!(!both.accepts("DP-2"));
        assert!(first.accepts("DP-2"));
        assert!(!first.accepts("DP-3"), "the bar's own monitors refuse it");
        assert!(bar.outputs_of(&ContentVariant::none()).accepts("eDP-1"));
        assert!(VariantOutputs::of_bar(patterns(&["DP-1"])).accepts("DP-1"));
        assert!(!VariantOutputs::of_bar(patterns(&["DP-1"])).accepts("DP-2"));
    }
}
