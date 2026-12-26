//! The rules between the keys of one bar, which no single key can check.
use super::animation::{AnimationConfig, AnimationError};
use super::bar::BarConfig;
use super::bar_error::BarConfigError;
use super::bar_types::{DismissTrigger, Exclusivity, KeyboardMode};
use super::placement::Extent;

impl BarConfig {
    /// Every rule between `keyboard` and `dismiss` this bar breaks: `escape` needs a keyboard mode
    /// (`click_outside` and `click_other_bar` need none), and `exclusive` needs `escape` as a way out.
    #[must_use]
    pub fn validate(&self) -> Vec<BarConfigError> {
        self.validate_as(self.name().as_str())
    }

    /// [`BarConfig::validate`] with the errors naming the table `label` stands for.
    pub(crate) fn validate_as(&self, label: &str) -> Vec<BarConfigError> {
        let bar = || label.to_string();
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
        errors.extend(self.validate_placement(label));
        errors
    }

    /// Every rule between `anchor`, `width`, `height`, `edge` and `exclusive` this surface
    /// breaks.
    fn validate_placement(&self, label: &str) -> Vec<BarConfigError> {
        let bar = || label.to_string();
        let placement = self.placement();
        let extents = placement.extents();
        let reserved = self.exclusive() == Exclusivity::Reserved;
        let mut errors = Vec::new();
        if extents.width() == Extent::Auto && extents.height() == Extent::Auto {
            errors.push(BarConfigError::BothAuto { bar: bar() });
        }
        if !placement.corner_edge_fits() {
            errors.push(BarConfigError::EdgeNotOnCorner { bar: bar() });
        }
        if reserved && placement.touching_edge().is_none() {
            errors.push(BarConfigError::ExclusiveAtCentre { bar: bar() });
        } else if reserved && placement.across() == Extent::Fill {
            errors.push(BarConfigError::ExclusiveAcrossFill { bar: bar() });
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
