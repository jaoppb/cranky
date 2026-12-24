//! Mapping and unmapping bars to follow the bar states: what hiding and showing a bar do to its
//! surface, its popups and the frames its modules keep painting.

use super::bar_slide::{SlideClock, SlideRequest};
use super::bar_transition::Target;
use super::state::WaylandState;
use super::surface_handler::handle_cmd;
use super::types::{ConfigureGate, Resume, WaylandBar};
use cranky_config::domain::{BarConfig, Config, Visibility};
use cranky_events::signals::{BarSite, BarState, BarStatesMap};
use cranky_primitives::{BarName, MonitorId};
use std::time::Instant;
use tracing::debug;
use wayland_client::QueueHandle;
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;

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

    /// Whether a configure of `layer_surface` is to be acknowledged. A surface the compositor has
    /// taken off the screen has had the configures it had not heard back about discarded, so
    /// acknowledging one that crossed the unmapping on the wire is a protocol error; the configure
    /// that follows the next map is acknowledged instead, and covers it.
    pub(super) fn takes_ack(&self, layer_surface: &ZwlrLayerSurfaceV1) -> bool {
        self.bars
            .iter()
            .all(|bar| bar_takes_ack(bar, layer_surface))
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
        if animated {
            self.release_bar(index, clock.queue());
            self.begin_slide(SlideRequest::new(index, Target::Hidden), clock);
            return;
        }
        bar.slide = None;
        bar.surface.attach(None, 0, 0);
        bar.surface.commit();
        bar.canvas.content.unmapped();
    }

    /// Shows the bar at `index` again. A bar still in its hide transition turns around where it is; an
    /// unmapped one waits for the compositor's configure, which attaches the frames its modules
    /// held meanwhile, and makes its transition in when it is configured to.
    fn show_bar(&mut self, index: usize, clock: &SlideClock<'_>) {
        self.map_backdrop(index);
        let animated = self.animates(index);
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        log_bar_change("showing", &bar.bar_name, &bar.output_name);
        bar.visibility = Visibility::Shown;
        let mapped = bar.slide.is_some();
        self.restore_bar(index);
        if mapped {
            self.begin_slide(SlideRequest::new(index, Target::Shown), clock);
            self.attach_held_frames(index, clock.queue());
            return;
        }
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        bar.configure = ConfigureGate::Pending;
        bar.resume = Resume::LastFrame;
        if animated {
            self.begin_slide(SlideRequest::new(index, Target::Shown), clock);
        }
        if let Some(bar) = self.bars.get(index) {
            bar.surface.commit();
        }
    }

    /// Whether the bar at `index` makes a transition when it changes state: it is already in
    /// one, or its animation changes something the compositor can do. A fade it cannot do is
    /// reported once.
    fn animates(&mut self, index: usize) -> bool {
        self.warn_lost_fade(index);
        self.bars
            .get(index)
            .is_some_and(|bar| bar.slide.is_some() || self.effect_of(index).is_some())
    }

    /// Attaches the frames the bar at `index` held, now that it can take them.
    pub(super) fn attach_held_frames(&mut self, index: usize, queue_handle: &QueueHandle<Self>) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        if std::mem::take(&mut bar.resume) == Resume::LastFrame {
            attach_front(bar);
        }
        let held = std::mem::take(&mut bar.held);
        for command in held.values() {
            let _ = handle_cmd(self, queue_handle, command);
        }
        self.step_slide(index, &SlideClock::new(Instant::now(), queue_handle));
    }
}

/// Whether a configure of `layer_surface` is for `bar` or its backdrop and arrives while that
/// surface is off the screen, which is the one case it is not acknowledged.
fn bar_takes_ack(bar: &WaylandBar, layer_surface: &ZwlrLayerSurfaceV1) -> bool {
    if &bar.layer_surface == layer_surface {
        return bar.visibility == Visibility::Shown || bar.slide.is_some();
    }
    bar.backdrop
        .as_ref()
        .is_none_or(|backdrop| !backdrop.is_layer_surface(layer_surface) || backdrop.is_mapped())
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

/// Puts the frame `bar` attached before it was hidden back on its surface.
fn attach_front(bar: &mut WaylandBar) {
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
