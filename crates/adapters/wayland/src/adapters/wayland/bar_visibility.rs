//! Mapping and unmapping bars to follow the bar states: what hiding and showing a bar do to its
//! surface, its popups and the frames its modules keep painting.

use super::bar_geometry::physical_size;
use super::bar_resize::SizeChange;
use super::bar_slide::{SlideClock, SlideRequest};
use super::bar_transition::Target;
use super::state::WaylandState;
use super::surface_handler::handle_cmd;
use super::types::{ConfigureGate, Resume, WaylandBar};
use crate::adapters::shm::Front;
use cranky_config::domain::{BarConfig, Config, Visibility};
use cranky_events::signals::{BarSite, BarState, BarStatesMap};
use cranky_primitives::geometry::Size;
use cranky_primitives::{BarName, MonitorId};
use std::time::Instant;
use tracing::debug;
use wayland_client::QueueHandle;

impl WaylandState {
    /// What the bar `bar` should be doing on output `output`: what the published states say,
    /// else what its config says.
    pub(super) fn desired_visibility(&self, bar: &BarConfig, output: &str) -> Visibility {
        let site = BarSite::new(bar.name().clone(), MonitorId::new(output));
        self.hub.bars_rx().borrow().get(&site).map_or_else(
            || bar.visible(),
            cranky_events::signals::BarState::visibility,
        )
    }

    /// Maps or unmaps every bar whose surface differs from what `states` say.
    pub(super) fn apply_bar_states(
        &mut self,
        states: &BarStatesMap,
        queue_handle: &QueueHandle<Self>,
    ) {
        self.apply_bar_states_at(states, &SlideClock::new(Instant::now(), queue_handle));
    }

    /// [`Self::apply_bar_states`] with the clock `now` reads, for a slide that starts here.
    pub(super) fn apply_bar_states_at(&mut self, states: &BarStatesMap, clock: &SlideClock<'_>) {
        let config = self.hub.config_rx().borrow().clone();
        let changes: Vec<(usize, Visibility)> = self
            .bars
            .iter()
            .enumerate()
            .filter_map(|(index, bar)| {
                let desired = desired_in(bar, states, &config)?;
                (desired != bar.visibility).then_some((index, desired))
            })
            .collect();
        for (index, visibility) in changes {
            match visibility {
                Visibility::Hidden => self.hide_bar(index, clock),
                Visibility::Shown => self.show_bar(index, clock),
            }
        }
    }

    /// Whether the bar at `index` has a surface to attach to: it is shown, or still in the
    /// transition that hides it.
    pub(super) fn is_on_screen(&self, index: usize) -> bool {
        self.bars
            .get(index)
            .is_some_and(|bar| bar.visibility == Visibility::Shown || bar.slide.is_some())
    }

    /// Hides the bar at `index`: its popups and panels close, then it makes its transition when it is
    /// configured to, or an empty commit makes the compositor take it off the screen and give its
    /// exclusive zone back.
    fn hide_bar(&mut self, index: usize, clock: &SlideClock<'_>) {
        self.close_floating_of(index);
        self.unmap_backdrop(index);
        let animated = self.animates(index);
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        log_bar_change("hiding", &bar.bar_name, &bar.output_name);
        bar.visibility = Visibility::Hidden;
        // A bar still waiting for its first buffer has nothing to take off the screen.
        let entering = bar.resume == Resume::LastFrameEntering;
        if entering {
            bar.resume = Resume::LastFrame;
        }
        if animated && !entering {
            self.release_bar(index);
            self.begin_slide(SlideRequest::new(index, Target::Hidden), clock);
            return;
        }
        bar.slide = None;
        bar.surface.attach(None, 0, 0);
        bar.surface.commit();
        bar.canvas.content.unmapped();
    }

    /// Shows the bar at `index` again. A bar still in its hide transition turns around where it
    /// is. An unmapped one first takes what was recorded while it was hidden, then attaches the
    /// frames its modules held: at once on the configure it holds when the size it asks for is the
    /// one that configure answered, else on the compositor's next. Its transition in starts with
    /// that first buffer.
    fn show_bar(&mut self, index: usize, clock: &SlideClock<'_>) {
        let mapped = self.bars.get(index).is_some_and(|bar| bar.slide.is_some());
        self.apply_recorded(index);
        self.map_backdrop(index);
        let animated = self.animates(index);
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        log_bar_change("showing", &bar.bar_name, &bar.output_name);
        bar.visibility = Visibility::Shown;
        self.restore_bar(index);
        if mapped {
            self.begin_slide(SlideRequest::new(index, Target::Shown), clock);
            self.attach_held_frames_at(index, clock);
            return;
        }
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        bar.configure = ConfigureGate::Pending;
        bar.resume = if animated {
            Resume::LastFrameEntering
        } else {
            Resume::LastFrame
        };
        self.map_again(index, clock);
    }

    /// Applies what the render passes recorded on the hidden bar at `index`. A bar still mapped
    /// takes the layer alone, its size following on the next render pass as on any shown bar. A
    /// surface whose first configure has not been read keeps the record until it has, so that
    /// configure is not taken for the answer to the new size.
    fn apply_recorded(&mut self, index: usize) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        match (bar.slide.is_some(), bar.canvas.content.was_configured()) {
            (true, _) => bar.move_to_recorded_layer(),
            (false, true) => {
                let _: SizeChange = bar.adopt_recorded();
            }
            (false, false) => {}
        }
    }

    /// Maps the unmapped bar at `index`: on the configure its surface holds, with a render for what
    /// changed while it was hidden, else by the commit that asks for one. A new size waits for
    /// its own configure.
    fn map_again(&mut self, index: usize, clock: &SlideClock<'_>) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        if !bar.canvas.content.holds_configure() {
            bar.surface.commit();
            return;
        }
        if bar.pending_resize.is_some() {
            return;
        }
        bar.configure.mark_configured();
        self.attach_held_frames_at(index, clock);
        self.request_render();
    }

    /// Whether the bar at `index` makes a transition when it changes state: it is already in
    /// one, or its animation changes something the compositor can do. A fade it cannot do is
    /// reported once.
    fn animates(&mut self, index: usize) -> bool {
        self.warn_lost_fade(index);
        self.warn_lost_slide(index);
        self.bars
            .get(index)
            .is_some_and(|bar| bar.slide.is_some() || self.effect_of(index).is_some())
    }

    /// Attaches the frames the bar at `index` held, now that it can take them.
    pub(super) fn attach_held_frames(&mut self, index: usize, queue_handle: &QueueHandle<Self>) {
        self.attach_held_frames_at(index, &SlideClock::new(Instant::now(), queue_handle));
    }

    /// [`Self::attach_held_frames`] with the clock `clock` reads, which a transition in that is
    /// still due starts at.
    pub(super) fn attach_held_frames_at(&mut self, index: usize, clock: &SlideClock<'_>) {
        let resume = self
            .bars
            .get_mut(index)
            .map(|bar| std::mem::take(&mut bar.resume));
        if resume == Some(Resume::LastFrameEntering) {
            self.start_entrance(index, clock);
        }
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        if resume.is_some_and(|resume| resume != Resume::Nothing) {
            attach_front(bar);
        }
        let held = std::mem::take(&mut bar.held);
        for command in held.values() {
            let _ = handle_cmd(self, clock.queue(), command);
        }
        self.step_slide(index, clock);
    }
}

/// What `states` say `bar` should be doing, else what its config says; `None` for a bar the
/// config no longer has.
fn desired_in(bar: &WaylandBar, states: &BarStatesMap, config: &Config) -> Option<Visibility> {
    let site = BarSite::new(bar.bar_name.clone(), MonitorId::new(&bar.output_name));
    states
        .get(&site)
        .map(BarState::visibility)
        .or_else(|| config.bars().get(&bar.bar_name).map(BarConfig::visible))
}

/// Puts the frame `bar` attached before it was hidden back on its surface, when that frame is
/// still there and has the configured size; else the held frames are the first it shows.
fn attach_front(bar: &mut WaylandBar) {
    let configured = physical_size(Size::new(bar.width, bar.height), bar.scale);
    let kept = Size::new(bar.shm_buffer.width(), bar.shm_buffer.height());
    if kept != configured || bar.shm_buffer.front() == Front::Blank {
        return;
    }
    bar.surface.set_buffer_scale(bar.scale);
    bar.surface
        .attach(Some(bar.shm_buffer.front_buffer()), 0, 0);
    bar.surface.damage_buffer(
        0,
        0,
        super::floating_anchor::to_i32(bar.shm_buffer.width()),
        super::floating_anchor::to_i32(bar.shm_buffer.height()),
    );
    bar.surface.commit();
    bar.shm_buffer.mark_front_busy();
    bar.canvas.content.attached();
}

/// Logs that the bar `bar` on `output` is `doing` something to its visibility.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_bar_change(doing: &str, bar: &BarName, output: &str) {
    debug!("{doing} bar {} on output {output}", bar.as_str());
}
