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

    /// Whether a rule of this bar depends on which monitor has the focus.
    #[must_use]
    pub fn watches_focus(&self) -> bool {
        self.rules().iter().any(|rule| rule.focused().is_some())
    }

    /// Every cross-key rule broken by a rule laid over this bar alone, and by all of them laid
    /// over it together. Empty when the bar itself is invalid, since that is reported on its own.
    #[must_use]
    pub fn validate_rules(&self) -> Vec<BarConfigError> {
        if !self.validate().is_empty() {
            return Vec::new();
        }
        let mut errors = self.rules_invalid_alone();
        errors.extend(self.rules_invalid_together());
        errors
    }

    /// The cross-key rules each rule breaks when laid over this bar by itself.
    fn rules_invalid_alone(&self) -> Vec<BarConfigError> {
        self.rules()
            .iter()
            .enumerate()
            .flat_map(|(index, rule)| self.invalid_alone(index, rule))
            .collect()
    }

    /// The cross-key rules `rule`, the one at `index`, breaks when laid over this bar by itself.
    fn invalid_alone(&self, index: usize, rule: &BarRule) -> Vec<BarConfigError> {
        let alone = rule.overrides().apply_to(self.clone());
        let bar = self.name().as_str();
        alone
            .validate()
            .into_iter()
            .map(|error| BarConfigError::RuleInvalidAlone {
                bar: bar.to_string(),
                index: index.saturating_add(1),
                reason: error.to_string(),
            })
            .collect()
    }

    /// The cross-key rules broken when every rule is laid over this bar in file order.
    fn rules_invalid_together(&self) -> Vec<BarConfigError> {
        let together = self
            .rules()
            .iter()
            .fold(self.clone(), |bar, rule| rule.overrides().apply_to(bar));
        together
            .validate()
            .into_iter()
            .map(|error| BarConfigError::RuleInvalidMerged {
                bar: self.name().as_str().to_string(),
                reason: error.to_string(),
            })
            .collect()
    }
}
