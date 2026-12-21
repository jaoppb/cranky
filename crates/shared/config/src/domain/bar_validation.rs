//! The rules between the keys of one bar, which no single key can check.
use super::animation::{AnimationConfig, AnimationError};
use super::bar::BarConfig;
use super::bar_error::BarConfigError;
use super::bar_types::{DismissTrigger, KeyboardMode};

impl BarConfig {
    /// Every rule between `keyboard` and `dismiss` this bar breaks: `escape` needs a keyboard mode
    /// (`click_outside` and `click_other_bar` need none), and `exclusive` needs `escape` as a way out.
    #[must_use]
    pub fn validate(&self) -> Vec<BarConfigError> {
        let bar = || self.name().as_str().to_string();
        let dismiss = self.dismiss();
        let keyboard = self.keyboard();
        let mut errors = Vec::new();
        if dismiss.contains(&DismissTrigger::Escape) && keyboard == KeyboardMode::None {
            errors.push(BarConfigError::EscapeNeedsKeyboard { bar: bar() });
        }
        if keyboard == KeyboardMode::Exclusive && !dismiss.contains(&DismissTrigger::Escape) {
            errors.push(BarConfigError::ExclusiveNeedsEscape { bar: bar() });
        }
        if let Err(error) = self.resolved_animation() {
            errors.push(BarConfigError::InvalidAnimation { bar: bar(), error });
        }
        errors
    }
}

impl BarConfig {
    /// Whether this bar, or any of its rules, lists `trigger` in `dismiss`.
    #[must_use]
    pub fn ever_dismisses_on(&self, trigger: DismissTrigger) -> bool {
        self.dismiss().contains(&trigger)
            || self.rules().iter().any(|rule| {
                rule.overrides()
                    .dismiss()
                    .is_some_and(|dismiss| dismiss.contains(&trigger))
            })
    }

    /// The animation this bar has, its `[animation]` layers merged and read.
    ///
    /// # Errors
    ///
    /// The first thing wrong with the merged table.
    pub fn resolved_animation(&self) -> Result<AnimationConfig, AnimationError> {
        AnimationConfig::from_options(self.animation())
    }
}
