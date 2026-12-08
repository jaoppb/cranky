//! Resizing a bar at runtime: how a bar moves to the geometry its content and its output ask
//! for, and the bound that stops a resize loop. A resize re-tiles every window on the output, so
//! it goes out once per render pass, and a bar that keeps resizing keeps its last size.
use super::bar_geometry::BarGeometry;
use super::types::WaylandBar;
use cranky_config::domain::Visibility;
use tracing::{debug, warn};

/// How many size changes in a row a bar makes before it keeps the size it has.
pub(super) const RESIZE_BOUND: u32 = 8;

/// Whether a render pass changed the bar's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SizeChange {
    /// The bar asks for a geometry other than the one it has.
    Changed,
    /// The bar already has the geometry it asks for.
    Unchanged,
}

/// What a bar may do about a size change it is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BudgetState {
    /// The change may go out.
    Within,
    /// This change is the first past the bound: it is refused, and worth a warning.
    Exhausted,
    /// The bound was passed already: the change is refused quietly.
    Held,
}

/// Counts the size changes a bar made one render pass after another; a pass that leaves the size
/// as it is starts the count again.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct ResizeBudget {
    consecutive: u32,
    basis: Option<BarGeometry>,
}

impl ResizeBudget {
    /// Notes the geometry the bar would have with nothing measured, which moves when its config
    /// or its output does, and gives the budget back when it has: a bar that stopped following
    /// its content takes such a change at once.
    pub(super) fn rebase(&mut self, basis: BarGeometry) {
        if self.basis != Some(basis) {
            *self = Self {
                consecutive: 0,
                basis: Some(basis),
            };
        }
    }

    /// Records one render pass, and says whether the bar may change its size in it.
    pub(super) fn record(&mut self, change: SizeChange) -> BudgetState {
        if change == SizeChange::Unchanged {
            self.consecutive = 0;
            return BudgetState::Within;
        }
        self.consecutive = self.consecutive.saturating_add(1);
        match self.consecutive.cmp(&RESIZE_BOUND.saturating_add(1)) {
            std::cmp::Ordering::Less => BudgetState::Within,
            std::cmp::Ordering::Equal => BudgetState::Exhausted,
            std::cmp::Ordering::Greater => BudgetState::Held,
        }
    }
}

/// Moves `bar` to `wanted`, the geometry its config and its measures ask for, unless it has it,
/// or it is hidden (it takes the change when it is shown, which measures it again). A bar whose
/// size depends on runtime (`basis` is the geometry it would have with nothing measured) is
/// bounded in how many times in a row it changes size; a change of its config, its output or its
/// visibility gives the bound back.
pub(super) fn adopt_geometry(
    bar: &mut WaylandBar,
    wanted: BarGeometry,
    basis: Option<BarGeometry>,
) {
    if bar.visibility == Visibility::Hidden {
        bar.budget = ResizeBudget::default();
        return;
    }
    let change = if bar.geometry == wanted {
        SizeChange::Unchanged
    } else {
        SizeChange::Changed
    };
    let state = match basis {
        Some(basis) => {
            bar.budget.rebase(basis);
            bar.budget.record(change)
        }
        None => BudgetState::Within,
    };
    match (change, state) {
        (SizeChange::Unchanged, _) | (_, BudgetState::Held) => {}
        (SizeChange::Changed, BudgetState::Exhausted) => log_resize_bound(bar),
        (SizeChange::Changed, BudgetState::Within) => reload_bar_geometry(bar, wanted),
    }
}

/// Hot-reloads `bar` to `geometry`: its anchors, size, margins and zone go out together with one
/// commit, and the size asked for waits for the compositor's configure, which a newer resize
/// replaces.
pub(super) fn reload_bar_geometry(bar: &mut WaylandBar, geometry: BarGeometry) {
    log_reloading(bar);
    if bar.geometry.requested_size() != geometry.requested_size() {
        bar.pending_resize = Some(geometry.requested_size());
    }
    bar.geometry = geometry;
    geometry.apply(&bar.layer_surface);
    bar.surface.commit();
}

/// Logs that `bar` is hot-reloaded.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_reloading(bar: &WaylandBar) {
    debug!("Hot-reloading bar geometry for output: {}", bar.output_name);
}

/// Warns that `bar` stopped following its size, keeping the one it has.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_resize_bound(bar: &WaylandBar) {
    warn!(
        "bar on {} resized {} times in a row: keeping {}x{}",
        bar.output_name, RESIZE_BOUND, bar.width, bar.height
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Changes up to the bound go out; the next is refused with one warning, and the ones after
    /// it quietly.
    #[test]
    fn the_bound_refuses_the_change_after_eight_in_a_row() {
        let mut budget = ResizeBudget::default();
        for _ in 0..RESIZE_BOUND {
            assert_eq!(budget.record(SizeChange::Changed), BudgetState::Within);
        }
        assert_eq!(budget.record(SizeChange::Changed), BudgetState::Exhausted);
        assert_eq!(budget.record(SizeChange::Changed), BudgetState::Held);
        assert_eq!(budget.record(SizeChange::Changed), BudgetState::Held);
    }

    /// A pass that leaves the size as it is starts the count again, so content that settles is
    /// never refused.
    #[test]
    fn a_stable_pass_starts_the_count_again() {
        let mut budget = ResizeBudget::default();
        for _ in 0..RESIZE_BOUND {
            budget.record(SizeChange::Changed);
        }
        assert_eq!(budget.record(SizeChange::Unchanged), BudgetState::Within);
        assert_eq!(budget.record(SizeChange::Changed), BudgetState::Within);
        for _ in 1..RESIZE_BOUND {
            assert_eq!(budget.record(SizeChange::Changed), BudgetState::Within);
        }
        assert_eq!(budget.record(SizeChange::Changed), BudgetState::Exhausted);
    }
}
