//! The slide of a bar through its edge as a clock-free state machine: where the bar is, from
//! the time it started, so the adapter only has to ask and move the surface there.
use cranky_config::domain::{AnimationConfig, Easing, Edge};
use std::time::{Duration, Instant};

/// How long past its duration a slide waits for a frame callback before it is forced to its end,
/// for a compositor that sends none to a surface it does not show.
const DEADLINE_MARGIN: Duration = Duration::from_millis(100);

/// Where a slide ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    /// Fully on the output, where the bar rests.
    Shown,
    /// Fully past its edge.
    Hidden,
}

impl Target {
    /// How far past its edge the bar is at this end: 0 shown, 1 hidden.
    const fn position(self) -> f64 {
        match self {
            Self::Shown => 0.0,
            Self::Hidden => 1.0,
        }
    }

    /// The other end.
    pub(super) const fn opposite(self) -> Self {
        match self {
            Self::Shown => Self::Hidden,
            Self::Hidden => Self::Shown,
        }
    }
}

/// Whether a frame callback is already asked for, so a slide never has two chains of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pacing {
    /// No callback is outstanding.
    Idle,
    /// A callback will wake the next step.
    Waiting,
}

/// One slide, from where it started to `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Transition {
    from: f64,
    target: Target,
    start: Instant,
    duration: Duration,
    full: Duration,
    easing: Easing,
}

impl Transition {
    /// A slide from the opposite end to `target`, started at `now`.
    pub(super) fn start(target: Target, now: Instant, animation: &AnimationConfig) -> Self {
        Self {
            from: target.opposite().position(),
            target,
            start: now,
            duration: animation.duration(),
            full: animation.duration(),
            easing: animation.easing(),
        }
    }

    /// This slide turned around at `now`: it continues from where the bar is, to the end it left,
    /// and takes the time already spent, so it neither jumps nor starts over.
    #[must_use]
    pub(super) fn reversed(&self, now: Instant) -> Self {
        let spent = now.saturating_duration_since(self.start).min(self.duration);
        Self {
            from: self.position_at(now),
            target: self.target.opposite(),
            start: now,
            duration: spent.min(self.full),
            full: self.full,
            easing: self.easing,
        }
    }

    /// The end this slide goes to.
    pub(super) const fn target(&self) -> Target {
        self.target
    }

    /// How far past its edge the bar is at `now`: 0 shown, 1 hidden.
    pub(super) fn position_at(&self, now: Instant) -> f64 {
        let share = self.share_at(now);
        let end = self.target.position();
        (end - self.from).mul_add(self.easing.apply(share), self.from)
    }

    /// Whether the slide has run its duration by `now`.
    pub(super) fn is_done_at(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start) >= self.duration
    }

    /// When the slide is forced to its end if no frame callback got it there.
    pub(super) fn deadline(&self) -> Instant {
        let end = self.start.checked_add(self.duration).unwrap_or(self.start);
        end.checked_add(DEADLINE_MARGIN).unwrap_or(end)
    }

    /// The share of the duration that has passed by `now`, from 0 to 1.
    fn share_at(&self, now: Instant) -> f64 {
        if self.duration.is_zero() {
            return 1.0;
        }
        let passed = now.saturating_duration_since(self.start);
        (passed.as_secs_f64() / self.duration.as_secs_f64()).min(1.0)
    }
}

/// A slide of one bar: its transition, the edge it goes through, and its frame pacing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct BarSlide {
    pub(super) transition: Transition,
    pub(super) edge: Edge,
    pub(super) pacing: Pacing,
    /// When the bar last moved, none before its first step.
    pub(super) last_step: Option<Instant>,
}

impl BarSlide {
    /// Whether a step at `now` comes sooner than `interval` after the last one, so the bar waits
    /// for a later frame callback; the first step of a slide is never held back.
    pub(super) fn is_throttled(&self, now: Instant, interval: Option<Duration>) -> bool {
        let (Some(last), Some(interval)) = (self.last_step, interval) else {
            return false;
        };
        now.saturating_duration_since(last) < interval
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::AnimationConfig;
    use cranky_primitives::{DynamicValue, ModuleOptions};
    use std::collections::HashMap;

    fn linear(millis: f64) -> AnimationConfig {
        let table = HashMap::from([
            ("kind".to_string(), DynamicValue::String("slide".into())),
            ("duration_ms".to_string(), DynamicValue::Number(millis)),
            ("easing".to_string(), DynamicValue::String("linear".into())),
        ]);
        AnimationConfig::from_options(&ModuleOptions::new(table)).expect("valid animation")
    }

    fn after(origin: Instant, millis: u64) -> Instant {
        origin
            .checked_add(Duration::from_millis(millis))
            .expect("an instant")
    }

    #[test]
    fn a_hide_goes_from_shown_to_hidden_over_its_duration() {
        let origin = Instant::now();
        let slide = Transition::start(Target::Hidden, origin, &linear(200.0));

        assert!(slide.position_at(origin).abs() < 1e-9);
        assert!((slide.position_at(after(origin, 100)) - 0.5).abs() < 1e-9);
        assert!((slide.position_at(after(origin, 200)) - 1.0).abs() < 1e-9);
        assert!(!slide.is_done_at(after(origin, 199)));
        assert!(slide.is_done_at(after(origin, 200)));
    }

    #[test]
    fn a_show_goes_from_hidden_to_shown() {
        let origin = Instant::now();
        let slide = Transition::start(Target::Shown, origin, &linear(100.0));

        assert!((slide.position_at(origin) - 1.0).abs() < 1e-9);
        assert!(slide.position_at(after(origin, 100)).abs() < 1e-9);
    }

    #[test]
    fn the_position_stays_at_the_end_past_the_duration() {
        let origin = Instant::now();
        let slide = Transition::start(Target::Hidden, origin, &linear(100.0));

        assert!((slide.position_at(after(origin, 5000)) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_reversal_continues_from_the_current_position_without_a_jump() {
        let origin = Instant::now();
        let hide = Transition::start(Target::Hidden, origin, &linear(200.0));
        let turn = after(origin, 50);

        let show = hide.reversed(turn);

        assert_eq!(show.target(), Target::Shown);
        assert!((show.position_at(turn) - hide.position_at(turn)).abs() < 1e-9);
    }

    #[test]
    fn a_reversal_takes_the_time_already_spent_not_the_full_duration() {
        let origin = Instant::now();
        let hide = Transition::start(Target::Hidden, origin, &linear(200.0));
        let turn = after(origin, 50);

        let show = hide.reversed(turn);

        assert!(!show.is_done_at(after(origin, 99)));
        assert!(show.is_done_at(after(origin, 100)));
        assert!(show.position_at(after(origin, 100)).abs() < 1e-9);
    }

    #[test]
    fn a_reversal_the_instant_after_the_start_has_nowhere_to_go() {
        let origin = Instant::now();
        let hide = Transition::start(Target::Hidden, origin, &linear(200.0));

        let show = hide.reversed(origin);

        assert!(show.position_at(origin).abs() < 1e-9);
        assert!(show.is_done_at(origin));
    }

    #[test]
    fn the_deadline_is_the_end_plus_a_margin() {
        let origin = Instant::now();
        let slide = Transition::start(Target::Hidden, origin, &linear(180.0));

        assert_eq!(slide.deadline(), after(origin, 280));
    }

    #[test]
    fn opposite_targets_swap() {
        assert_eq!(Target::Shown.opposite(), Target::Hidden);
        assert_eq!(Target::Hidden.opposite(), Target::Shown);
    }
}
