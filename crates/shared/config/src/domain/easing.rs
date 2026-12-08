//! The curves a slide can follow: how far along the way the bar is after a share of the time.
use cranky_primitives::DynamicValue;

use super::animation::{AnimationError, written};

/// How many halvings locate the curve's parameter for an x: far below a pixel.
const BISECTIONS: u32 = 32;

/// The two control points of a CSS-style cubic Bézier running from (0, 0) to (1, 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    first: (f64, f64),
    second: (f64, f64),
}

impl CubicBezier {
    /// The curve through control points `first` and `second`, each an (x, y), or `None` when an
    /// x value is outside 0 to 1, where the curve would not be a function of time.
    #[must_use]
    pub fn new(first: (f64, f64), second: (f64, f64)) -> Option<Self> {
        let valid = (0.0..=1.0).contains(&first.0) && (0.0..=1.0).contains(&second.0);
        valid.then_some(Self { first, second })
    }

    /// The y of the curve where its x is `progress`, from 0 to 1.
    #[must_use]
    pub fn solve(&self, progress: f64) -> f64 {
        let (low, high) = (0..BISECTIONS).fold((0.0, 1.0), |range, _| self.narrow(range, progress));
        axis(self.first.1, self.second.1, f64::midpoint(low, high))
    }

    /// The half of `range` of curve parameters that holds the one whose x is `progress`.
    fn narrow(&self, range: (f64, f64), progress: f64) -> (f64, f64) {
        let middle = f64::midpoint(range.0, range.1);
        if axis(self.first.0, self.second.0, middle) < progress {
            (middle, range.1)
        } else {
            (range.0, middle)
        }
    }
}

/// One coordinate of the curve at parameter `param`, given its two control values.
fn axis(first: f64, second: f64, param: f64) -> f64 {
    let rest = 1.0 - param;
    (3.0 * rest * param).mul_add(rest.mul_add(first, param * second), param.powi(3))
}

/// How a slide's progress follows the time that has passed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Easing {
    /// Constant speed.
    Linear,
    /// Starts slowly and speeds up.
    EaseIn,
    /// Starts fast and slows down.
    #[default]
    EaseOut,
    /// Slow at both ends.
    EaseInOut,
    /// A curve of the file's own.
    CubicBezier(CubicBezier),
}

impl Easing {
    /// The progress of the slide, from 0 to 1, after the share `time` of its duration, from 0 to 1;
    /// a value outside that range is clamped first.
    #[must_use]
    pub fn apply(&self, time: f64) -> f64 {
        let time = time.clamp(0.0, 1.0);
        match self {
            Self::Linear => time,
            Self::EaseIn => css((0.42, 0.0), (1.0, 1.0)).solve(time),
            Self::EaseOut => css((0.0, 0.0), (0.58, 1.0)).solve(time),
            Self::EaseInOut => css((0.42, 0.0), (0.58, 1.0)).solve(time),
            Self::CubicBezier(curve) => curve.solve(time),
        }
    }

    /// The easing `value` names, as written under `easing`.
    pub(super) fn from_value(value: &DynamicValue) -> Result<Self, AnimationError> {
        let text = value.as_str().unwrap_or_default();
        match text {
            "linear" => Ok(Self::Linear),
            "ease_in" => Ok(Self::EaseIn),
            "ease_out" => Ok(Self::EaseOut),
            "ease_in_out" => Ok(Self::EaseInOut),
            _ => bezier_of(text, value),
        }
    }
}

/// A named curve's control points, which are all valid x values.
const fn css(first: (f64, f64), second: (f64, f64)) -> CubicBezier {
    CubicBezier { first, second }
}

/// The `cubic_bezier(x1, y1, x2, y2)` in `text`; `value` is what an error names.
fn bezier_of(text: &str, value: &DynamicValue) -> Result<Easing, AnimationError> {
    let unknown = || AnimationError::UnknownEasing {
        value: written(value),
    };
    let inner = text
        .strip_prefix("cubic_bezier(")
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or_else(unknown)?;
    let numbers: Vec<f64> = inner
        .split(',')
        .map(|part| part.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|_| unknown())?;
    let [first_x, first_y, second_x, second_y] = *numbers.as_slice() else {
        return Err(unknown());
    };
    CubicBezier::new((first_x, first_y), (second_x, second_y))
        .map(Easing::CubicBezier)
        .ok_or_else(|| AnimationError::BezierOutOfRange {
            value: written(value),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(easing: &str) -> DynamicValue {
        DynamicValue::String(easing.to_string())
    }

    #[test]
    fn every_curve_starts_at_zero_and_ends_at_one() {
        for name in ["linear", "ease_in", "ease_out", "ease_in_out"] {
            let easing = Easing::from_value(&text(name)).unwrap();
            assert!(easing.apply(0.0).abs() < 1e-6, "{name} start");
            assert!((easing.apply(1.0) - 1.0).abs() < 1e-6, "{name} end");
        }
    }

    #[test]
    fn ease_in_lags_and_ease_out_leads_the_linear_middle() {
        assert!(Easing::EaseIn.apply(0.5) < 0.5);
        assert!(Easing::EaseOut.apply(0.5) > 0.5);
        assert!((Easing::EaseInOut.apply(0.5) - 0.5).abs() < 1e-6);
        assert!((Easing::Linear.apply(0.25) - 0.25).abs() < 1e-9);
    }

    #[test]
    fn input_outside_zero_to_one_is_clamped() {
        assert!((Easing::EaseOut.apply(-3.0)).abs() < 1e-6);
        assert!((Easing::EaseOut.apply(7.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_cubic_bezier_with_the_linear_control_points_is_linear() {
        let easing = Easing::from_value(&text("cubic_bezier(0.25, 0.25, 0.75, 0.75)")).unwrap();
        assert!((easing.apply(0.3) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn a_cubic_bezier_may_overshoot_in_y() {
        let easing = Easing::from_value(&text("cubic_bezier(0.2, 1.5, 0.2, 1)")).unwrap();
        assert!(easing.apply(0.5) > 1.0);
    }

    #[test]
    fn a_cubic_bezier_with_x_outside_zero_to_one_is_refused() {
        let error = Easing::from_value(&text("cubic_bezier(1.2, 0, 0.5, 1)")).unwrap_err();
        assert!(matches!(error, AnimationError::BezierOutOfRange { .. }));
    }

    #[test]
    fn a_malformed_easing_is_unknown() {
        for bad in ["bounce", "cubic_bezier(1, 2)", "cubic_bezier(a, b, c, d)"] {
            let error = Easing::from_value(&text(bad)).unwrap_err();
            assert!(
                matches!(error, AnimationError::UnknownEasing { .. }),
                "{bad}"
            );
        }
    }
}
