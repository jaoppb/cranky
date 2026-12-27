//! The bar a monitor shows: the base with every rule that matches the monitor laid over it.
use cranky_primitives::MonitorFocus;

use super::bar::BarConfig;
use super::bar_error::BarConfigError;
use super::bar_rule::BarRule;

/// A bar resolved for one output and focus state, with the rules that took part.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedBar {
    bar: BarConfig,
    applied: Vec<usize>,
    skipped: Vec<usize>,
}

impl ResolvedBar {
    /// The bar with every applied rule merged over it.
    #[must_use]
    pub const fn bar(&self) -> &BarConfig {
        &self.bar
    }

    /// The positions, from 0, of the rules that matched and were applied.
    #[must_use]
    pub fn applied(&self) -> &[usize] {
        &self.applied
    }

    /// The positions, from 0, of the rules that matched but were left out because applying them
    /// broke a cross-key rule that no check at load could see.
    #[must_use]
    pub fn skipped(&self) -> &[usize] {
        &self.skipped
    }
}

impl ResolvedBar {
    /// This resolution with the rule at `index` laid over its bar, or left out when that would
    /// leave the bar invalid.
    fn lay(mut self, index: usize, rule: &BarRule) -> Self {
        let candidate = rule.overrides().apply_to(self.bar.clone());
        if candidate.validate().is_empty() {
            self.bar = candidate;
            self.applied.push(index);
        } else {
            self.skipped.push(index);
        }
        self
    }
}

impl BarConfig {
    /// This bar as `output` shows it while it has `focus`: every matching rule merged over it in
    /// file order, so a later rule wins. A rule that would leave the bar invalid is skipped.
    #[must_use]
    pub fn resolve(&self, output: &str, focus: MonitorFocus) -> ResolvedBar {
        let unruled = ResolvedBar {
            bar: self.clone(),
            applied: Vec::new(),
            skipped: Vec::new(),
        };
        self.rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.matches(output, focus))
            .fold(unruled, |resolved, (index, rule)| resolved.lay(index, rule))
    }

    /// Every cross-key rule broken by a rule laid over this bar alone, and by all of them laid
    /// over it together. Empty when the bar itself is invalid, since that is reported on its own.
    #[must_use]
    pub fn validate_rules(&self) -> Vec<BarConfigError> {
        self.validate_rules_as(self.name().as_str())
    }

    /// [`BarConfig::validate_rules`] with the errors naming the table `label` stands for.
    pub(crate) fn validate_rules_as(&self, label: &str) -> Vec<BarConfigError> {
        if !self.validate_as(label).is_empty() {
            return Vec::new();
        }
        let mut errors = self.rules_invalid_alone(label);
        errors.extend(self.rules_invalid_together(label));
        errors
    }

    /// The cross-key rules each rule breaks when laid over this bar by itself.
    fn rules_invalid_alone(&self, label: &str) -> Vec<BarConfigError> {
        self.rules()
            .iter()
            .enumerate()
            .flat_map(|(index, rule)| self.invalid_alone((label, index), rule))
            .collect()
    }

    /// The cross-key rules `rule`, the one at `index`, breaks when laid over this bar by itself.
    fn invalid_alone(&self, (label, index): (&str, usize), rule: &BarRule) -> Vec<BarConfigError> {
        let alone = rule.overrides().apply_to(self.clone());
        alone
            .validate_as(label)
            .into_iter()
            .map(|error| BarConfigError::RuleInvalidAlone {
                bar: label.to_string(),
                index: index.saturating_add(1),
                reason: error.to_string(),
            })
            .collect()
    }

    /// The cross-key rules broken when every rule is laid over this bar in file order.
    fn rules_invalid_together(&self, label: &str) -> Vec<BarConfigError> {
        let together = self
            .rules()
            .iter()
            .fold(self.clone(), |bar, rule| rule.overrides().apply_to(bar));
        together
            .validate_as(label)
            .into_iter()
            .map(|error| BarConfigError::RuleInvalidMerged {
                bar: label.to_string(),
                reason: error.to_string(),
            })
            .collect()
    }
}
