//! What a slider holds besides its value: the range it moves over and the script function it calls
//! on a change, and the maths that turns a pointer position or a wheel notch into a value.
use super::action::UiAction;
use crate::styling::domain::ProgressValue;
use serde::Deserialize;

/// The lowest value of a slider that sets no `min`.
const DEFAULT_MIN: f32 = 0.0;
/// The highest value of a slider that sets no `max`.
const DEFAULT_MAX: f32 = 100.0;
/// The distance between two values of a slider that sets no `step`.
const DEFAULT_STEP: f32 = 1.0;

/// The values a slider can take: from `min` to `max`, in multiples of `step` counted from `min`.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct SliderRange {
    min: f32,
    max: f32,
    step: f32,
}

impl Default for SliderRange {
    fn default() -> Self {
        Self {
            min: DEFAULT_MIN,
            max: DEFAULT_MAX,
            step: DEFAULT_STEP,
        }
    }
}

impl SliderRange {
    /// The range a script described, each bound optional. A `min` that is not a number or a `max`
    /// that is not above it makes the pair fall back to 0 and 100, and a `step` that is not a
    /// positive number to 1; each fallback logs one warning, so Lua and Rhai fall back alike.
    #[must_use]
    pub fn from_script(min: Option<f32>, max: Option<f32>, step: Option<f32>) -> Self {
        let defaults = Self::default();
        let low = min.unwrap_or(defaults.min);
        let high = max.unwrap_or(defaults.max);
        let step_size = step.unwrap_or(defaults.step);
        let bounds_valid = low.is_finite() && high.is_finite() && high > low;
        let step_valid = step_size.is_finite() && step_size > 0.0;
        if !bounds_valid {
            log_invalid_bounds(low, high);
        }
        if !step_valid {
            log_invalid_step(step_size);
        }
        Self {
            min: if bounds_valid { low } else { defaults.min },
            max: if bounds_valid { high } else { defaults.max },
            step: if step_valid { step_size } else { defaults.step },
        }
    }

    /// The lowest value.
    #[must_use]
    pub const fn min(&self) -> f32 {
        self.min
    }

    /// The highest value.
    #[must_use]
    pub const fn max(&self) -> f32 {
        self.max
    }

    /// The distance between two values.
    #[must_use]
    pub const fn step(&self) -> f32 {
        self.step
    }

    /// `value` held inside the range and moved to the nearest multiple of the step from `min`; a
    /// value that is not a number is `min`.
    #[must_use]
    pub fn snap(&self, value: f32) -> f32 {
        if value.is_nan() {
            return self.min;
        }
        let clamped = value.clamp(self.min, self.max);
        let steps = ((clamped - self.min) / self.step).round();
        steps.mul_add(self.step, self.min).min(self.max)
    }

    /// Where `value` sits in the range, from 0 at `min` to 1 at `max`, held inside that.
    #[must_use]
    pub fn fraction(&self, value: f32) -> f32 {
        if value.is_nan() {
            return 0.0;
        }
        ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
    }

    /// The value `fraction` of the way along the range, snapped to the step.
    #[must_use]
    pub fn value_at(&self, fraction: f32) -> f32 {
        let along = fraction.clamp(0.0, 1.0);
        self.snap(along.mul_add(self.max - self.min, self.min))
    }

    /// `current` moved `notches` steps up (positive) or down (negative), held inside the range.
    #[must_use]
    pub fn stepped(&self, current: f32, notches: i16) -> f32 {
        self.snap(f32::from(notches).mul_add(self.step, self.snap(current)))
    }
}

/// Logs that a slider's `min` and `max` are not two numbers with `max` above `min`, so the range
/// is 0 to 100.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_invalid_bounds(min: f32, max: f32) {
    tracing::warn!(
        min,
        max,
        "slider `min` and `max` must be numbers with `max` above `min`; using 0 to 100"
    );
}

/// Logs that a slider's `step` is not a positive number, so the step is 1.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_invalid_step(step: f32) {
    tracing::warn!(step, "slider `step` must be a positive number; using 1");
}

/// What a slider asks of the runtime: its range and the script call that hears of a change. A
/// slider with no call is inert: it is drawn, and nothing acts on the pointer for it.
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct SliderSpec {
    #[serde(default)]
    range: SliderRange,
    #[serde(default)]
    on_change: Option<UiAction>,
}

/// What a script gave for a slider, each part optional: its value, the three numbers of its range
/// and its `on_change` action. A number that is NaN stands for one that was not a number.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SliderParams {
    /// The value the slider shows.
    pub value: Option<f32>,
    /// The lowest value.
    pub min: Option<f32>,
    /// The highest value.
    pub max: Option<f32>,
    /// The distance between two values.
    pub step: Option<f32>,
    /// What the slider calls on a change.
    pub on_change: Option<UiAction>,
}

impl SliderSpec {
    /// The slider `params` describe, with how far along its range it is: the range falls back as
    /// [`SliderRange::from_script`] says, and the value is held inside it and on its step, `min`
    /// when there is none.
    #[must_use]
    pub fn from_script(params: SliderParams) -> (ProgressValue, Self) {
        let range = SliderRange::from_script(params.min, params.max, params.step);
        let value = range.snap(params.value.unwrap_or_else(|| range.min()));
        let fraction = ProgressValue::new(range.fraction(value)).unwrap_or_default();
        (fraction, Self::new(range, params.on_change))
    }

    /// A slider over `range` that calls `on_change`, if it has one, when its value changes.
    #[must_use]
    pub const fn new(range: SliderRange, on_change: Option<UiAction>) -> Self {
        Self { range, on_change }
    }

    /// The values the slider can take.
    #[must_use]
    pub const fn range(&self) -> &SliderRange {
        &self.range
    }

    /// What the slider calls on a change, if anything.
    #[must_use]
    pub const fn on_change(&self) -> Option<&UiAction> {
        self.on_change.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(left: f32, right: f32) -> bool {
        (left - right).abs() < 1e-4
    }

    fn range(min: f32, max: f32, step: f32) -> SliderRange {
        SliderRange::from_script(Some(min), Some(max), Some(step))
    }

    #[test]
    fn an_unset_range_is_zero_to_one_hundred_by_one() {
        assert_eq!(
            SliderRange::from_script(None, None, None),
            SliderRange::default()
        );
        let defaults = SliderRange::default();
        assert!(close(defaults.min(), 0.0) && close(defaults.max(), 100.0));
        assert!(close(defaults.step(), 1.0));
    }

    #[test]
    fn bad_bounds_fall_back_together_and_a_bad_step_alone() {
        let reversed = range(10.0, 5.0, 2.0);
        assert!(close(reversed.min(), 0.0) && close(reversed.max(), 100.0));
        assert!(close(reversed.step(), 2.0));
        let empty = range(7.0, 7.0, 1.0);
        assert!(close(empty.max(), 100.0));
        let nan = SliderRange::from_script(Some(f32::NAN), None, None);
        assert_eq!(nan, SliderRange::default());
        let flat = range(10.0, 20.0, 0.0);
        assert!(close(flat.min(), 10.0) && close(flat.max(), 20.0));
        assert!(close(flat.step(), 1.0));
        assert!(close(range(0.0, 10.0, -3.0).step(), 1.0));
    }

    #[test]
    fn snapping_holds_a_value_inside_the_range_on_the_step_grid() {
        let steps = range(10.0, 50.0, 8.0);
        assert!(close(steps.snap(5.0), 10.0));
        assert!(close(steps.snap(60.0), 50.0));
        assert!(close(steps.snap(21.0), 18.0));
        assert!(close(steps.snap(23.0), 26.0));
        assert!(close(steps.snap(f32::NAN), 10.0));
        assert!(close(range(10.0, 45.0, 8.0).snap(45.0), 42.0));
        // Rounding up to 12 would pass the maximum, so the value stops at it.
        assert!(close(range(0.0, 10.0, 4.0).snap(10.0), 10.0));
    }

    #[test]
    fn a_fraction_is_the_position_between_min_and_max() {
        let bounds = range(20.0, 120.0, 1.0);
        assert!(close(bounds.fraction(20.0), 0.0));
        assert!(close(bounds.fraction(70.0), 0.5));
        assert!(close(bounds.fraction(500.0), 1.0));
        assert!(close(bounds.fraction(-5.0), 0.0));
        assert!(close(bounds.value_at(0.5), 70.0));
        assert!(close(bounds.value_at(1.5), 120.0));
        assert!(close(bounds.value_at(-1.0), 20.0));
    }

    #[test]
    fn a_value_at_a_fraction_snaps_to_the_step() {
        let coarse = range(0.0, 100.0, 10.0);
        assert!(close(coarse.value_at(0.34), 30.0));
        assert!(close(coarse.value_at(0.36), 40.0));
    }

    #[test]
    fn stepping_moves_by_whole_steps_and_stops_at_the_ends() {
        let coarse = range(0.0, 100.0, 5.0);
        assert!(close(coarse.stepped(50.0, 2), 60.0));
        assert!(close(coarse.stepped(50.0, -3), 35.0));
        assert!(close(coarse.stepped(98.0, 5), 100.0));
        assert!(close(coarse.stepped(2.0, -5), 0.0));
        assert!(close(coarse.stepped(52.0, 1), 55.0));
    }

    #[test]
    fn a_script_slider_is_snapped_and_reported_as_a_fraction() {
        let params = SliderParams {
            value: Some(33.0),
            min: Some(0.0),
            max: Some(50.0),
            step: Some(10.0),
            on_change: None,
        };
        let (fraction, spec) = SliderSpec::from_script(params);
        assert!(close(fraction.value(), 0.6));
        assert!(close(spec.range().step(), 10.0));
        let (low, _) = SliderSpec::from_script(SliderParams::default());
        assert!(close(low.value(), 0.0));
        let (high, _) = SliderSpec::from_script(SliderParams {
            value: Some(900.0),
            ..SliderParams::default()
        });
        assert!(close(high.value(), 1.0));
        let (nan, _) = SliderSpec::from_script(SliderParams {
            value: Some(f32::NAN),
            ..SliderParams::default()
        });
        assert!(close(nan.value(), 0.0));
    }

    #[test]
    fn a_spec_exposes_its_range_and_call() {
        let spec = SliderSpec::default();
        assert!(spec.on_change().is_none());
        assert_eq!(spec.range(), &SliderRange::default());
    }
}
