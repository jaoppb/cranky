//! Sliding and fading a bar: the layer surface is moved by its margin and every surface of the
//! bar is dimmed by its alpha multiplier, one commit per frame, and the module subsurfaces follow
//! the root, so no module repaints.
use super::bar_fade::{AlphaSource, fade, restore_opacity};
use super::bar_transition::{BarSlide, Effect, Pacing, Target, Transition};
use super::slide_path::{SlidePath, SlideRoute};
use super::state::WaylandState;
use super::types::WaylandBar;
use cranky_config::domain::AnimationConfig;
use cranky_primitives::geometry::Size;
use cranky_primitives::{BarName, Edge};
use std::time::{Duration, Instant};
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::alpha_modifier::v1::client::wp_alpha_modifier_v1::WpAlphaModifierV1;

/// Which bar a frame callback paces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BarTick {
    bar: BarName,
    output: String,
}

/// The moment a slide is stepped at and the queue the frame callbacks it asks for go to.
#[derive(Debug, Clone, Copy)]
pub(super) struct SlideClock<'a> {
    now: Instant,
    queue: &'a QueueHandle<WaylandState>,
}

impl<'a> SlideClock<'a> {
    /// The clock reading `now`, asking for its callbacks on `queue`.
    pub(super) const fn new(now: Instant, queue: &'a QueueHandle<WaylandState>) -> Self {
        Self { now, queue }
    }

    /// The moment of this clock.
    pub(super) const fn now(&self) -> Instant {
        self.now
    }

    /// The queue the callbacks go to.
    pub(super) const fn queue(&self) -> &'a QueueHandle<WaylandState> {
        self.queue
    }
}

/// A slide of the bar at `index` to `target`.
#[derive(Debug, Clone, Copy)]
pub(super) struct SlideRequest {
    index: usize,
    target: Target,
}

impl SlideRequest {
    /// The request to slide the bar at `index` to `target`.
    pub(super) const fn new(index: usize, target: Target) -> Self {
        Self { index, target }
    }
}

impl WaylandState {
    /// The animation the bar at `index` has on its output, as its config and rules resolve it;
    /// none when the config has no such bar or its table is invalid.
    pub(super) fn animation_of(&self, index: usize) -> AnimationConfig {
        let Some(bar) = self.bars.get(index) else {
            return AnimationConfig::default();
        };
        let focus = self.hub.hyprland_rx().borrow().focus_of(&bar.output_name);
        let rx = self.hub.config_rx();
        let config = rx.borrow();
        config
            .bars()
            .get(&bar.bar_name)
            .and_then(|found| {
                found
                    .resolve(&bar.output_name, focus)
                    .bar()
                    .resolved_animation()
                    .ok()
            })
            .unwrap_or_default()
    }

    /// The edge the bar at `index` slides through: its animation's `direction`, else the edge
    /// it touches; `None` at the centre with no `direction`.
    pub(super) fn slide_side(&self, index: usize) -> Option<Edge> {
        let direction = self.animation_of(index).direction();
        direction.or_else(|| self.touching_edge_of(index))
    }

    /// The edge the bar at `index` touches on its output, as its rules resolve it.
    fn touching_edge_of(&self, index: usize) -> Option<Edge> {
        let bar = self.bars.get(index)?;
        let focus = self.hub.hyprland_rx().borrow().focus_of(&bar.output_name);
        let rx = self.hub.config_rx();
        let resolved = rx
            .borrow()
            .bars()
            .get(&bar.bar_name)
            .map(|found| found.resolve(&bar.output_name, focus))?;
        resolved.bar().placement().touching_edge()
    }

    /// The edge and the output the bar at `index` slides on.
    fn slide_route_of(&self, index: usize) -> Option<SlideRoute> {
        let side = self.slide_side(index).unwrap_or(Edge::Top);
        let bar = self.bars.get(index)?;
        let output = self
            .outputs
            .iter()
            .find(|info| info.name == bar.output_name)
            .and_then(|info| info.extent.size(info.scale));
        Some(SlideRoute::new(side, output))
    }

    /// Slides the bar at `index` to `target`: a slide already under way turns around from where it
    /// is, else a new one starts. The exclusive zone and the pointer input change here, once.
    pub(super) fn begin_slide(&mut self, request: SlideRequest, clock: &SlideClock<'_>) {
        self.arm_slide(request, clock);
        self.step_slide(request.index, clock);
    }

    /// Starts the transition in of the bar at `index` and puts it where that starts, without a
    /// commit: the attach that follows carries it.
    pub(super) fn start_entrance(&mut self, index: usize, clock: &SlideClock<'_>) {
        self.arm_slide(SlideRequest::new(index, Target::Shown), clock);
        let alpha = self.outputs.alpha_modifier.clone();
        if let Some(bar) = self.bars.get_mut(index) {
            advance(bar, clock, alpha.as_ref());
        }
    }

    /// The transition [`Self::begin_slide`] makes, not yet stepped.
    fn arm_slide(&mut self, request: SlideRequest, clock: &SlideClock<'_>) {
        let SlideRequest { index, target } = request;
        let now = clock.now();
        let animation = self.animation_of(index);
        let effect = self.effect_of(index).unwrap_or(Effect::Slide);
        let Some(route) = self.slide_route_of(index) else {
            return;
        };
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        bar.slide = Some(bar.slide.map_or_else(
            || BarSlide::new(Transition::start(target, now, &animation), route, effect),
            |slide| slide.turned(now),
        ));
    }

    /// The shortest time between two steps of a slide, as `[rendering]` limits the frame rate.
    fn step_interval(&self) -> Option<Duration> {
        self.hub
            .config_rx()
            .borrow()
            .rendering()
            .min_step_interval()
    }

    /// Moves the bar at `index` to where its slide has it at `now`, and asks for the frame
    /// callback of the next step; a slide that has run its duration ends instead. A step that
    /// comes sooner than the `[rendering]` frame limit allows leaves the bar where it is and only
    /// asks for the next callback (a callback is only delivered after a commit, which changes
    /// nothing on screen).
    pub(super) fn step_slide(&mut self, index: usize, clock: &SlideClock<'_>) {
        let interval = self.step_interval();
        let alpha = self.outputs.alpha_modifier.clone();
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        let Some(slide) = bar.slide.as_mut() else {
            return;
        };
        let now = clock.now();
        if slide.transition.is_done_at(now) {
            self.finish_slide(index);
            return;
        }
        if !slide.is_throttled(now, interval) {
            advance(bar, clock, alpha.as_ref());
        }
        if bar.configure.is_configured() {
            request_next_frame(bar, clock.queue);
            bar.surface.commit();
        }
    }

    /// Puts the bar at `index` at its end state: a hidden bar is unmapped at rest, a shown one
    /// rests where it sits.
    pub(super) fn finish_slide(&mut self, index: usize) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        let Some(slide) = bar.slide.take() else {
            return;
        };
        let [top, right, bottom, left] = bar.geometry.rest_margin();
        bar.layer_surface.set_margin(top, right, bottom, left);
        restore_anchors(bar, &slide);
        match slide.transition.target() {
            Target::Hidden => {
                bar.surface.attach(None, 0, 0);
                restore_opacity(bar);
                bar.surface.commit();
                bar.canvas.content.unmapped();
            }
            Target::Shown if bar.configure.is_configured() => {
                restore_opacity(bar);
                bar.surface.commit();
            }
            Target::Shown => restore_opacity(bar),
        }
    }

    /// Takes the exclusive zone and the pointer input from the bar at `index`, as a hide starts.
    pub(super) fn release_bar(&mut self, index: usize) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        bar.geometry.release_zone(&bar.layer_surface);
        bar.release_input();
    }

    /// Gives the exclusive zone and the pointer input back to the bar at `index`, as a show starts.
    pub(super) fn restore_bar(&mut self, index: usize) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        bar.geometry.restore_zone(&bar.layer_surface);
        bar.follow_input();
    }

    /// When the first slide in flight has to be forced to its end, if any is.
    pub(super) fn next_slide_deadline(&self) -> Option<Instant> {
        self.bars
            .iter()
            .filter_map(|bar| bar.slide.as_ref().map(|slide| slide.transition.deadline()))
            .min()
    }

    /// Ends every slide whose deadline has passed at `now`, for the compositors that send no
    /// frame callback to a surface they do not show.
    pub(super) fn expire_slides(&mut self, now: Instant) {
        let expired: Vec<usize> = self
            .bars
            .iter()
            .enumerate()
            .filter(|(_, bar)| {
                bar.slide
                    .as_ref()
                    .is_some_and(|slide| slide.transition.deadline() <= now)
            })
            .map(|(index, _)| index)
            .collect();
        for index in expired {
            self.finish_slide(index);
        }
    }

    /// Paces the slide of `tick`'s bar: its frame callback arrived, so it takes its next step.
    fn on_frame(&mut self, tick: &BarTick, clock: &SlideClock<'_>) {
        let Some(index) = self.bar_position(&tick.bar, &tick.output) else {
            return;
        };
        if let Some(slide) = self.bars.get_mut(index).and_then(|bar| bar.slide.as_mut()) {
            slide.pacing = Pacing::Idle;
        }
        self.step_slide(index, clock);
    }
}

/// Takes the step of `bar`'s transition at the moment of `clock`: moves it, then dims it when
/// the compositor can; the root's commit is the caller's.
fn advance(bar: &mut WaylandBar, clock: &SlideClock<'_>, alpha: Option<&WpAlphaModifierV1>) {
    place(bar, clock.now());
    if let Some(manager) = alpha {
        fade(bar, clock.now(), &AlphaSource::new(manager, clock.queue()));
    }
}

/// Notes the step of `bar`'s transition at `now`, and moves the bar to where its slide has it
/// when it slides.
fn place(bar: &mut WaylandBar, now: Instant) {
    let Some(slide) = bar.slide.as_mut() else {
        return;
    };
    slide.last_step = Some(now);
    if !slide.effect.slides() {
        return;
    }
    let position = slide.transition.position_at(now);
    let slide = *slide;
    path_of(bar, &slide).place(&bar.layer_surface, position);
}

/// Puts back the anchors of `bar` when `slide`, now over, had anchored it anew, and its zone
/// when it ends shown.
fn restore_anchors(bar: &WaylandBar, slide: &BarSlide) {
    if !path_of(bar, slide).reanchors() {
        return;
    }
    bar.geometry.reanchor(&bar.layer_surface);
    if slide.transition.target() == Target::Shown {
        bar.geometry.restore_zone(&bar.layer_surface);
    }
}

/// The path `slide` takes `bar` along, as the bar is sized now.
fn path_of(bar: &WaylandBar, slide: &BarSlide) -> SlidePath {
    let configured = Size::new(bar.width, bar.height);
    bar.geometry.slide_path(slide.route, configured)
}

/// Asks for the frame callback of the next step of `bar`'s slide, unless one is outstanding.
fn request_next_frame(bar: &mut WaylandBar, queue: &QueueHandle<WaylandState>) {
    let Some(slide) = bar.slide.as_mut() else {
        return;
    };
    if slide.pacing == Pacing::Idle {
        slide.pacing = Pacing::Waiting;
        bar.surface.frame(queue, tick_of(bar));
    }
}

/// The tick of the callback the bar `bar` asks for.
fn tick_of(bar: &WaylandBar) -> BarTick {
    BarTick {
        bar: bar.bar_name.clone(),
        output: bar.output_name.clone(),
    }
}

impl Dispatch<WlCallback, BarTick> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &WlCallback,
        event: wl_callback::Event,
        tick: &BarTick,
        _conn: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_callback::Event::Done { .. }) {
            state.on_frame(tick, &SlideClock::new(Instant::now(), queue_handle));
        }
    }
}
