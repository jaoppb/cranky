//! A bar that waits to change size. A surface with a picture on screen keeps its size until the
//! frames of the new one are in, so no compositor stretches the old picture into it: what such a
//! bar waits for, the sizes asked of the compositor that no configure confirmed yet, and the
//! release that sends the size and the frames together.

use super::bar_geometry::{BarGeometry, physical_size};
use super::bar_resize::reload_bar_geometry;
use super::bar_slide::{SlideClock, place};
use super::command::SurfaceCommand;
use super::focus::monitor_focus;
use super::state::WaylandState;
use super::surface_handler::commit_tree;
use super::types::{Resume, WaylandBar};
use crate::ports::SurfaceWait;
use cranky_config::domain::{Extent, Visibility};
use cranky_events::signals::BarSite;
use cranky_module_runtime::ports::SurfaceParent;
use cranky_primitives::MonitorId;
use cranky_primitives::geometry::Size;
use cranky_primitives::render::Measure;
use std::collections::VecDeque;
use tracing::{debug, error};

/// What a bar that waits to resize waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Waiting {
    /// A frame said its module's measure changed, and no other size is asked for yet.
    Frame,
    /// The geometry a render pass, a frame's overhang or a show asks for.
    Size(BarGeometry),
}

/// Which of the sizes asked a configure answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    /// The newest, or a size of the compositor's own choice: the bar takes the configure.
    Current,
    /// One that a later request replaced: the configure changes nothing.
    Older,
}

/// The sizes committed that no configure confirmed, oldest first, a zero axis being one the
/// compositor sizes.
#[derive(Debug, Default)]
pub(super) struct Unconfirmed(VecDeque<Size>);

impl Unconfirmed {
    /// Notes that `size` was asked of the compositor.
    pub(super) fn push(&mut self, size: Size) {
        self.0.push_back(size);
    }

    /// Whether every size asked was confirmed or given up on.
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Drops the sizes whose configures the compositor will not send.
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// Takes a configure of `configured` on a bar sized `current`: the sizes up to the one it
    /// answers are confirmed, and one that answers none empties the list.
    pub(super) fn answer(&mut self, configured: Size, current: Size) -> Answer {
        let found = self
            .0
            .iter()
            .position(|asked| answers(*asked, (configured, current)));
        let older = found.filter(|index| index.saturating_add(1) < self.0.len());
        let Some(index) = older else {
            self.0.clear();
            return Answer::Current;
        };
        self.0.drain(..=index);
        Answer::Older
    }
}

/// Whether a configure of `configured` is what asking for `asked` gets on a bar sized `current`.
fn answers(asked: Size, (configured, current): (Size, Size)) -> bool {
    let axis = |(asked, configured, current): (u32, u32, u32)| {
        asked == configured || (asked == 0 && configured == current)
    };
    axis((asked.width(), configured.width(), current.width()))
        && axis((asked.height(), configured.height(), current.height()))
}

/// Moves `bar` to `geometry`: at once, unless a new size would stretch the picture on its screen,
/// when the bar waits for the frames of that size.
pub(super) fn follow_geometry(bar: &mut WaylandBar, geometry: BarGeometry) {
    if !bar.shows_picture() {
        reload_bar_geometry(bar, geometry);
        return;
    }
    if geometry.requested_size() != bar.geometry.requested_size() {
        bar.resize.wait_for(Waiting::Size(geometry));
        return;
    }
    bar.resize.forget_waited_size();
    if geometry != bar.geometry {
        reload_bar_geometry(bar, geometry);
    }
}

impl WaylandBar {
    /// Whether the bar is on screen with a buffer, which a size sent alone would stretch.
    pub(super) fn shows_picture(&self) -> bool {
        self.visibility == Visibility::Shown
            && self.configure.is_configured()
            && self.resume == Resume::Nothing
            && self.canvas.content.has_buffer()
    }

    /// Whether the bar's frames are kept for a resize rather than attached.
    pub(super) const fn is_waiting(&self) -> bool {
        self.resize.waiting().is_some()
    }

    /// The surface size `geometry` asks for, an axis the compositor sizes staying as it is.
    fn size_under(&self, geometry: BarGeometry) -> Size {
        let asked = geometry.requested_size();
        let keep = |asked: u32, current: u32| if asked == 0 { current } else { asked };
        Size::new(
            keep(asked.width(), self.width),
            keep(asked.height(), self.height),
        )
    }

    /// The size the root is to paint the bar at: the one the bar waits to take, else the one it
    /// has.
    pub(super) fn paint_size(&self) -> Size {
        match self.resize.waiting() {
            Some(Waiting::Size(geometry)) => *geometry.body(self.size_under(geometry)).size(),
            _ => *self.body().size(),
        }
    }

    /// Takes the null buffer just committed: the configures it discards confirm nothing.
    pub(super) fn unmapped(&mut self) {
        if self.canvas.content.has_buffer() {
            self.unconfirmed.clear();
        }
        self.canvas.content.unmapped();
    }
}

impl WaylandState {
    /// Starts the wait of the bar at `index`, turned around while still mapped, when a frame it
    /// kept while hidden is of a new measure.
    pub(super) fn await_kept_frames(&mut self, index: usize) {
        let early = self.bars.get(index).is_some_and(|bar| {
            bar.held
                .values()
                .any(|command| self.is_early(index, command))
        });
        if let Some(bar) = self.bars.get_mut(index).filter(|_| early) {
            bar.resize.wait_for_frame();
        }
    }

    /// Starts the wait of the bar at `index` when `cmd` is a frame it must not show yet.
    pub(super) fn await_early_frame(&mut self, index: usize, cmd: &SurfaceCommand) {
        if !self.is_early(index, cmd) {
            return;
        }
        if let Some(bar) = self.bars.get_mut(index) {
            bar.resize.wait_for_frame();
        }
    }

    /// Whether `cmd` is a frame of a new measure for a bar on screen that is sized by its
    /// content, whose new size is still to be asked for.
    fn is_early(&self, index: usize, cmd: &SurfaceCommand) -> bool {
        cmd.frame().measure() == Measure::Changed
            && matches!(cmd.parent(), None | Some(SurfaceParent::Bar))
            && self.bars.get(index).is_some_and(WaylandBar::shows_picture)
            && self.is_content_sized(index)
    }

    /// Whether the bar at `index` has an `auto` side, as its config and rules resolve it.
    fn is_content_sized(&self, index: usize) -> bool {
        let Some(bar) = self.bars.get(index) else {
            return false;
        };
        let focus = monitor_focus(&self.hub, &bar.output_name);
        let rx = self.hub.config_rx();
        let config = rx.borrow();
        config.bars().get(&bar.bar_name).is_some_and(|found| {
            let resolved = found.resolve(&bar.output_name, focus);
            let extents = resolved.bar().placement().extents();
            [extents.width(), extents.height()].contains(&Extent::Auto)
        })
    }

    /// The bars that wait to resize, each with the size it waits for, if one is asked yet.
    pub(super) fn waiting_bars(&self) -> Vec<SurfaceWait> {
        self.bars
            .iter()
            .filter_map(|bar| {
                let awaited = match bar.resize.waiting()? {
                    Waiting::Frame => None,
                    Waiting::Size(geometry) => Some(geometry.requested_size()),
                };
                let site = BarSite::new(bar.bar_name.clone(), MonitorId::new(&bar.output_name));
                Some(SurfaceWait::new(site, awaited))
            })
            .collect()
    }

    /// Ends the wait of the bar of `site`, if that bar is still there.
    pub(super) fn release_site_wait(&mut self, site: &BarSite, clock: &SlideClock<'_>) {
        if let Some(index) = self.bar_position(site.bar(), site.output().as_str()) {
            self.release_bar_wait(index, clock);
        }
    }

    /// Ends the wait of the bar at `index`: sends the size it waits for, with the frames of that
    /// size when the root painted one, and attaches the frames kept.
    pub(super) fn release_bar_wait(&mut self, index: usize, clock: &SlideClock<'_>) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        let Some(waiting) = bar.resize.take_waiting() else {
            return;
        };
        let mut held: Vec<SurfaceCommand> = std::mem::take(&mut bar.held).into_values().collect();
        if let Waiting::Size(geometry) = waiting {
            send_size(bar, geometry, (&mut held, clock));
            self.publish_surface_size(index);
        }
        // With no frame left a commit would only attach the picture of the old size again.
        if held.is_empty() {
            return;
        }
        if let Err(error) = commit_tree(self, clock.queue(), (index, &held)) {
            log_lost_frames(&error);
        }
    }
}

/// Gives the layer surface of `bar` the size of `geometry`. With a root frame of that size in
/// `held` the requests are left for the frames' commit to carry; without one the size goes alone
/// and the frames of another size than the bar has are dropped.
fn send_size(
    bar: &mut WaylandBar,
    geometry: BarGeometry,
    (held, clock): (&mut Vec<SurfaceCommand>, &SlideClock<'_>),
) {
    let target = bar.size_under(geometry);
    if has_root_of(held, physical_size(target, bar.scale)) {
        bar.unconfirmed.push(geometry.requested_size());
        (bar.width, bar.height) = (target.width(), target.height());
        bar.geometry = geometry;
        geometry.apply(&bar.layer_surface);
        place(bar, clock.now());
        return;
    }
    log_size_alone(bar);
    let current = physical_size(Size::new(bar.width, bar.height), bar.scale);
    held.retain(|command| command.parent().is_some() || *command.buffer().size() == current);
    reload_bar_geometry(bar, geometry);
}

/// Whether `held` has a root frame of `size` physical pixels.
fn has_root_of(held: &[SurfaceCommand], size: Size) -> bool {
    held.iter()
        .any(|command| command.parent().is_none() && *command.buffer().size() == size)
}

/// Logs that `bar` is resized before its root painted at the new size.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_size_alone(bar: &WaylandBar) {
    debug!(
        "Resizing bar on output {} with no frame of the new size",
        bar.output_name
    );
}

/// Logs that the frames a bar kept for a resize could not be attached.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_lost_frames(error: &crate::ports::DisplayServerError) {
    error!("Failed to attach the frames kept for a resize: {error}");
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Size = Size::new(0, 40);
    const TALL: Size = Size::new(0, 60);
    const CURRENT: Size = Size::new(800, 60);

    fn asked(sizes: &[Size]) -> Unconfirmed {
        let mut unconfirmed = Unconfirmed::default();
        for size in sizes {
            unconfirmed.push(*size);
        }
        unconfirmed
    }

    /// A configure of a replaced size confirms it alone, so the newer one is still awaited.
    #[test]
    fn an_older_size_is_acknowledged_and_the_newer_one_stays_asked() {
        let mut unconfirmed = asked(&[SHORT, TALL]);

        let answer = unconfirmed.answer(Size::new(800, 40), CURRENT);

        assert_eq!(answer, Answer::Older);
        assert!(!unconfirmed.is_empty());
        assert_eq!(
            unconfirmed.answer(Size::new(800, 60), CURRENT),
            Answer::Current
        );
        assert!(unconfirmed.is_empty());
    }

    /// A size never asked is the compositor's own, which ends every wait for an answer.
    #[test]
    fn a_size_never_asked_empties_the_list() {
        let mut unconfirmed = asked(&[SHORT, TALL]);

        let answer = unconfirmed.answer(Size::new(800, 50), CURRENT);

        assert_eq!(answer, Answer::Current);
        assert!(unconfirmed.is_empty());
    }

    /// An axis asked as 0 matches only the length the bar has, not whatever is configured.
    #[test]
    fn a_zero_axis_is_compared_with_the_bar() {
        let mut unconfirmed = asked(&[SHORT, TALL]);

        let answer = unconfirmed.answer(Size::new(640, 40), CURRENT);

        assert_eq!(answer, Answer::Current);
        assert!(unconfirmed.is_empty());
    }
}
