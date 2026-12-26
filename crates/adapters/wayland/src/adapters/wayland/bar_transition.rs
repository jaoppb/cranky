//! The transition of a bar (its slide through its edge, its fade, or both) as a clock-free state
//! machine: where the bar is, from the time it started, so the adapter only has to ask and move
//! the surface there.
use super::slide_path::SlideRoute;
use cranky_config::domain::{AnimationConfig, AnimationKind, Easing};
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

/// Whether the compositor can fade a surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AlphaSupport {
    /// `wp_alpha_modifier_v1` is bound.
    Present,
    /// It is not: a fade is dropped.
    Missing,
}

/// What a transition changes on its bar at each step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    /// The margin: the bar moves through its edge.
    Slide,
    /// The opacity: the bar fades in place.
    Fade,
    /// Both.
    SlideFade,
}

impl Effect {
    /// The effect `kind` has with `support`: without the protocol a fade is nothing and a slide
    /// with a fade is a slide.
    pub(super) const fn for_kind(kind: AnimationKind, support: AlphaSupport) -> Option<Self> {
        match (kind, support) {
            (AnimationKind::Slide, AlphaSupport::Present | AlphaSupport::Missing)
            | (AnimationKind::SlideFade, AlphaSupport::Missing) => Some(Self::Slide),
            (AnimationKind::Fade, AlphaSupport::Present) => Some(Self::Fade),
            (AnimationKind::SlideFade, AlphaSupport::Present) => Some(Self::SlideFade),
            (AnimationKind::None, AlphaSupport::Present | AlphaSupport::Missing)
            | (AnimationKind::Fade, AlphaSupport::Missing) => None,
        }
    }

    /// Whether the margin moves.
    pub(super) const fn slides(self) -> bool {
        matches!(self, Self::Slide | Self::SlideFade)
    }

    /// Whether the opacity changes.
    pub(super) const fn fades(self) -> bool {
        matches!(self, Self::Fade | Self::SlideFade)
    }
}

/// The multiplier of a fully opaque surface.
pub(super) const OPAQUE: u32 = u32::MAX;

/// The alpha multiplier of a bar `hidden` of the way to hidden: opaque at 0, transparent at 1,
/// clamped in between when an easing overshoots.
pub(super) fn multiplier(hidden: f64) -> u32 {
    let opacity = (1.0 - hidden).clamp(0.0, 1.0);
    format!("{:.0}", opacity * f64::from(u32::MAX))
        .parse()
        .unwrap_or(OPAQUE)
}

/// A transition of one bar: what it changes, the route it slides along and its frame pacing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct BarSlide {
    pub(super) transition: Transition,
    /// The way the margin moves.
    pub(super) route: SlideRoute,
    /// What each step changes: the margin, the opacity, or both.
    pub(super) effect: Effect,
    pub(super) pacing: Pacing,
    /// When the bar last moved, none before its first step.
    pub(super) last_step: Option<Instant>,
}

impl BarSlide {
    /// A transition of `effect` along `route`, not yet stepped.
    pub(super) const fn new(transition: Transition, route: SlideRoute, effect: Effect) -> Self {
        Self {
            transition,
            route,
            effect,
            pacing: Pacing::Idle,
            last_step: None,
        }
    }

    /// This transition turned around at `now`, keeping its effect and route.
    #[must_use]
    pub(super) fn turned(self, now: Instant) -> Self {
        Self {
            transition: self.transition.reversed(now),
            last_step: None,
            ..self
        }
    }

    /// The multiplier the bar had at its last step; none unless it fades and has stepped.
    pub(super) fn multiplier_at_last_step(&self) -> Option<u32> {
        if !self.effect.fades() {
            return None;
        }
        let last = self.last_step?;
        Some(multiplier(self.transition.position_at(last)))
    }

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

    fn fading(effect: Effect, target: Target, origin: Instant) -> BarSlide {
        let transition = Transition::start(target, origin, &linear(200.0));
        BarSlide::new(transition, SlideRoute::default(), effect)
    }

    fn stepped(slide: &BarSlide, moment: Instant) -> u32 {
        let mut slide = *slide;
        slide.last_step = Some(moment);
        slide.multiplier_at_last_step().expect("a fading slide")
    }

    #[test]
    fn the_multiplier_goes_from_opaque_to_transparent() {
        assert_eq!(multiplier(0.0), u32::MAX);
        assert_eq!(multiplier(1.0), 0);
        assert!(multiplier(0.5).abs_diff(u32::MAX / 2) <= 1);
    }

    #[test]
    fn the_multiplier_is_clamped_when_an_easing_overshoots() {
        assert_eq!(multiplier(-0.2), u32::MAX);
        assert_eq!(multiplier(1.3), 0);
    }

    #[test]
    fn a_fade_out_follows_the_transition() {
        let origin = Instant::now();
        let slide = fading(Effect::Fade, Target::Hidden, origin);

        assert_eq!(stepped(&slide, origin), u32::MAX);
        assert!(stepped(&slide, after(origin, 100)).abs_diff(u32::MAX / 2) <= 1);
        assert_eq!(stepped(&slide, after(origin, 200)), 0);
        let samples: Vec<u32> = [0, 50, 100, 150, 200]
            .iter()
            .map(|millis| stepped(&slide, after(origin, *millis)))
            .collect();
        assert!(
            samples.windows(2).all(|pair| pair[0] > pair[1]),
            "{samples:?}"
        );
    }

    #[test]
    fn a_fade_in_is_the_mirror() {
        let origin = Instant::now();
        let slide = fading(Effect::SlideFade, Target::Shown, origin);

        assert_eq!(stepped(&slide, origin), 0);
        assert!(stepped(&slide, after(origin, 100)).abs_diff(u32::MAX / 2) <= 1);
        assert_eq!(stepped(&slide, after(origin, 200)), u32::MAX);
    }

    #[test]
    fn a_turned_fade_continues_from_its_current_opacity() {
        let origin = Instant::now();
        let hide = fading(Effect::Fade, Target::Hidden, origin);
        let turn = after(origin, 50);

        let show = hide.turned(turn);

        assert!(stepped(&show, turn).abs_diff(stepped(&hide, turn)) <= 1);
        assert_eq!(stepped(&show, after(origin, 100)), u32::MAX);
    }

    #[test]
    fn a_slide_alone_has_no_multiplier() {
        let origin = Instant::now();
        let mut slide = fading(Effect::Slide, Target::Hidden, origin);
        slide.last_step = Some(origin);

        assert_eq!(slide.multiplier_at_last_step(), None);
    }

    #[test]
    fn a_fade_that_has_not_stepped_has_no_multiplier() {
        let slide = fading(Effect::Fade, Target::Hidden, Instant::now());

        assert_eq!(slide.multiplier_at_last_step(), None);
    }

    #[test]
    fn the_effect_falls_back_without_the_protocol() {
        use AlphaSupport::Missing;

        assert_eq!(Effect::for_kind(AnimationKind::None, Missing), None);
        assert_eq!(
            Effect::for_kind(AnimationKind::Slide, Missing),
            Some(Effect::Slide)
        );
        assert_eq!(Effect::for_kind(AnimationKind::Fade, Missing), None);
        assert_eq!(
            Effect::for_kind(AnimationKind::SlideFade, Missing),
            Some(Effect::Slide)
        );
    }

    #[test]
    fn the_effect_is_the_kind_with_the_protocol() {
        use AlphaSupport::Present;

        assert_eq!(Effect::for_kind(AnimationKind::None, Present), None);
        assert_eq!(
            Effect::for_kind(AnimationKind::Slide, Present),
            Some(Effect::Slide)
        );
        assert_eq!(
            Effect::for_kind(AnimationKind::Fade, Present),
            Some(Effect::Fade)
        );
        assert_eq!(
            Effect::for_kind(AnimationKind::SlideFade, Present),
            Some(Effect::SlideFade)
        );
    }

    #[test]
    fn an_effect_says_what_it_changes() {
        assert!(Effect::SlideFade.slides() && Effect::SlideFade.fades());
        assert!(Effect::Slide.slides() && !Effect::Slide.fades());
        assert!(!Effect::Fade.slides() && Effect::Fade.fades());
    }

    #[test]
    fn a_turned_transition_keeps_its_effect() {
        let origin = Instant::now();
        let slide = fading(Effect::SlideFade, Target::Hidden, origin);

        let turned = slide.turned(after(origin, 10));

        assert_eq!(turned.effect, Effect::SlideFade);
        assert_eq!(turned.route, SlideRoute::default());
        assert_eq!(turned.transition.target(), Target::Shown);
    }

    #[test]
    fn opposite_targets_swap() {
        assert_eq!(Target::Shown.opposite(), Target::Hidden);
        assert_eq!(Target::Hidden.opposite(), Target::Shown);
    }
}
