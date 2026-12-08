//! The rules between the keys of one bar, which no single key can check.
use super::bar::BarConfig;
use super::bar_error::BarConfigError;
use super::bar_types::{DismissTrigger, KeyboardMode};

impl BarConfig {
    /// Every rule between `keyboard` and `dismiss` this bar breaks: dismissing needs a keyboard
    /// mode, `focus_lost` needs `on_demand`, and `exclusive` needs `escape` as a way out.
    #[must_use]
    pub fn validate(&self) -> Vec<BarConfigError> {
        let bar = || self.name().as_str().to_string();
        let dismiss = self.dismiss();
        let keyboard = self.keyboard();
        let mut errors = Vec::new();
        if !dismiss.is_empty() && keyboard == KeyboardMode::None {
            errors.push(BarConfigError::DismissNeedsKeyboard { bar: bar() });
        }
        if dismiss.contains(&DismissTrigger::FocusLost) && keyboard != KeyboardMode::OnDemand {
            errors.push(BarConfigError::FocusLostNeedsOnDemand { bar: bar() });
        }
        if keyboard == KeyboardMode::Exclusive && !dismiss.contains(&DismissTrigger::Escape) {
            errors.push(BarConfigError::ExclusiveNeedsEscape { bar: bar() });
        }
        errors
    }
}
