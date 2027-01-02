//! Mapping and unmapping bars to follow the bar states: what hiding and showing a bar do to its
//! surface, its popups and the frames its modules keep painting.

use super::bar_debut::Debut;
use super::bar_geometry::physical_size;
use super::bar_resize::{SizeChange, Wanted};
use super::bar_slide::{SlideClock, SlideRequest};
use super::bar_transition::Target;
use super::bar_wait::Waiting;
use super::command::SurfaceCommand;
use super::state::WaylandState;
use super::surface_handler::place_cmd;
use super::types::{ConfigureGate, Resume, WaylandBar};
use crate::adapters::shm::Front;
use cranky_config::domain::{BarConfig, Visibility};
use cranky_events::signals::{BarSite, BarState, BarStatesMap};
use cranky_primitives::geometry::Size;
use cranky_primitives::{BarName, MonitorId};
use std::time::Instant;
use tracing::debug;
use wayland_client::QueueHandle;

impl WaylandState {
    /// What a new surface of the bar `bar` on output `output` starts as: what the published
    /// states say, else hidden, since the app publishes every surface and shows it once its
    /// content is measured.
    pub(super) fn desired_visibility(&self, bar: &BarConfig, output: &str) -> Visibility {
        let site = BarSite::new(bar.name().clone(), MonitorId::new(output));
        self.hub
            .bars_rx()
            .borrow()
            .get(&site)
            .map_or(Visibility::Hidden, BarState::visibility)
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
        let changes: Vec<(usize, Visibility)> = self
            .bars
            .iter()
            .enumerate()
            .filter_map(|(index, bar)| {
                let desired = desired_in(bar, states)?;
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

    /// What the surface of `bar` on `output` is to be once the app has published it: what the
    /// states say of the site, else what its config says.
    pub(super) fn first_visibility(&self, bar: &BarConfig, output: &str) -> Visibility {
        let site = BarSite::new(bar.name().clone(), MonitorId::new(output));
        self.hub
            .bars_rx()
            .borrow()
            .get(&site)
            .map_or_else(|| bar.visible(), BarState::visibility)
    }

    /// Takes every surface, none of which has a buffer yet, as hidden.
    pub(super) fn hide_new_bars(&mut self) {
        for index in 0..self.bars.len() {
            self.unmap_backdrop(index);
        }
        for bar in &mut self.bars {
            bar.visibility = Visibility::Hidden;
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
        bar.canvas.debut = Debut::Over;
        record_waited(bar);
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
        bar.unmapped();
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
        let resume = self.resume_on_map(index);
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        log_bar_change("showing", &bar.bar_name, &bar.output_name);
        bar.visibility = Visibility::Shown;
        self.restore_bar(index);
        if mapped {
            self.await_kept_frames(index);
            self.begin_slide(SlideRequest::new(index, Target::Shown), clock);
            self.attach_held_frames_at(index, clock);
            return;
        }
        self.await_configure(index, resume);
        self.map_again(index, clock);
    }

    /// What the first buffer of the bar at `index` does when it is mapped again.
    fn resume_on_map(&mut self, index: usize) -> Resume {
        if self.animates(index) {
            Resume::LastFrameEntering
        } else {
            Resume::LastFrame
        }
    }

    /// Has the unmapped bar at `index` attach its last frames on the compositor's next configure,
    /// as `resume` says.
    fn await_configure(&mut self, index: usize, resume: Resume) {
        if let Some(bar) = self.bars.get_mut(index) {
            bar.configure = ConfigureGate::Pending;
            bar.resume = resume;
        }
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
            (true, _) => wait_for_recorded(bar),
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
        if !bar.unconfirmed.is_empty() {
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

    /// Whether the bar at `index` is shown and configured but has had no buffer since its show.
    pub(super) fn awaits_first_buffer(&self, index: usize) -> bool {
        self.bars.get(index).is_some_and(|bar| {
            bar.visibility == Visibility::Shown
                && bar.configure.is_configured()
                && bar.resume != Resume::Nothing
        })
    }

    /// Attaches the frames the bar at `index` held, now that it can take them. A bar being shown
    /// keeps them until the root's frame has the configured size, so no other size is mapped.
    pub(super) fn attach_held_frames(&mut self, index: usize, queue_handle: &QueueHandle<Self>) {
        self.attach_held_frames_at(index, &SlideClock::new(Instant::now(), queue_handle));
    }

    /// [`Self::attach_held_frames`] with the clock `clock` reads, which a transition in that is
    /// still due starts at.
    pub(super) fn attach_held_frames_at(&mut self, index: usize, clock: &SlideClock<'_>) {
        if self.bars.get(index).is_some_and(lacks_first_buffer) {
            return;
        }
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
        let mut held: Vec<SurfaceCommand> = std::mem::take(&mut bar.held).into_values().collect();
        // The root first: it sizes the buffer the modules are blended into.
        held.sort_by_key(|command| command.parent().is_some());
        for command in &held {
            let _ = place_cmd(self, clock.queue(), command);
        }
        if resume.is_some_and(|resume| resume != Resume::Nothing) {
            self.open_debut(index, clock.queue());
        }
        self.step_slide(index, clock);
    }
}

/// Turns the wait of `bar`, now hidden, into the record a hidden bar keeps.
const fn record_waited(bar: &mut WaylandBar) {
    if let Some(Waiting::Size(geometry)) = bar.resize.take_waiting() {
        bar.resize.record(Wanted::new(geometry, bar.layer));
    }
}

/// Takes the record of a bar turned around while still mapped: its layer at once, and a size
/// once its frames are in.
fn wait_for_recorded(bar: &mut WaylandBar) {
    let Some(wanted) = bar.resize.take_wanted() else {
        return;
    };
    bar.move_to_layer(wanted.layer());
    if wanted.geometry().requested_size() != bar.geometry.requested_size() {
        bar.resize.wait_for(Waiting::Size(wanted.geometry()));
    }
}

/// What `states` say `bar` should be doing; `None` for a bar they do not name.
fn desired_in(bar: &WaylandBar, states: &BarStatesMap) -> Option<Visibility> {
    let site = BarSite::new(bar.bar_name.clone(), MonitorId::new(&bar.output_name));
    states.get(&site).map(BarState::visibility)
}

/// Whether `bar` is being shown and has nothing of the configured size to map with: neither the
/// root's held frame nor, when it holds none, the frame from before the hide.
fn lacks_first_buffer(bar: &WaylandBar) -> bool {
    if bar.resume == Resume::Nothing {
        return false;
    }
    let root = bar.held.values().find(|command| command.parent().is_none());
    root.map_or_else(
        || !keeps_frame(bar),
        |root| *root.buffer().size() != configured_size(bar),
    )
}

/// The size a buffer of `bar` has, in physical pixels, as its configure and scale make it.
fn configured_size(bar: &WaylandBar) -> Size {
    physical_size(Size::new(bar.width, bar.height), bar.scale)
}

/// Whether the frame `bar` attached before it was hidden is still there, at the configured size.
fn keeps_frame(bar: &WaylandBar) -> bool {
    let kept = Size::new(bar.shm_buffer.width(), bar.shm_buffer.height());
    kept == configured_size(bar) && bar.shm_buffer.front() == Front::Frame
}

/// Puts the frame `bar` attached before it was hidden back on its surface, when it has it.
fn attach_front(bar: &mut WaylandBar) {
    if !keeps_frame(bar) {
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
