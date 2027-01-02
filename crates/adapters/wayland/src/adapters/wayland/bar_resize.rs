//! Resizing a bar at runtime: how a bar moves to the geometry its content and its output ask
//! for, and the bound that stops a resize loop. A resize re-tiles every window on the output, so
//! it goes out once per render pass, and a bar that keeps resizing keeps its last size.
use super::bar_geometry::BarGeometry;
use super::bar_setup::layer_of;
use super::bar_wait::{Waiting, follow_geometry};
use super::types::WaylandBar;
use cranky_config::domain::{BarLayer, Visibility};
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

/// What a bar's resizing carries from one render pass to the next.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct ResizeState {
    budget: ResizeBudget,
    /// What the last render pass asked of the hidden bar, applied when it is shown.
    wanted: Option<Wanted>,
    /// How many logical pixels the root's last frame draws past the bar.
    overhang: u32,
    /// What the bar waits for before it changes size.
    waiting: Option<Waiting>,
}

impl ResizeState {
    /// How many logical pixels the root's last frame draws past the bar.
    pub(super) const fn overhang(&self) -> u32 {
        self.overhang
    }

    /// What the bar waits for, if it waits.
    pub(super) const fn waiting(&self) -> Option<Waiting> {
        self.waiting
    }

    /// Ends the wait, handing over what the bar waited for.
    pub(super) const fn take_waiting(&mut self) -> Option<Waiting> {
        self.waiting.take()
    }

    /// Makes the bar wait for `waiting`, in place of what it waited for.
    pub(super) const fn wait_for(&mut self, waiting: Waiting) {
        self.waiting = Some(waiting);
    }

    /// Makes the bar wait, keeping the size it already waits for.
    pub(super) const fn wait_for_frame(&mut self) {
        if self.waiting.is_none() {
            self.waiting = Some(Waiting::Frame);
        }
    }

    /// Drops the size waited for, the bar still keeping its frames until it is released.
    pub(super) const fn forget_waited_size(&mut self) {
        if self.waiting.is_some() {
            self.waiting = Some(Waiting::Frame);
        }
    }

    /// The geometry the bar is on its way to: the one it waits for, else `current`.
    const fn target(&self, current: BarGeometry) -> BarGeometry {
        match self.waiting {
            Some(Waiting::Size(geometry)) => geometry,
            _ => current,
        }
    }

    /// Records a hidden bar's `wanted`, which its show applies.
    pub(super) const fn record(&mut self, wanted: Wanted) {
        self.wanted = Some(wanted);
    }

    /// Takes what was recorded while the bar was hidden.
    pub(super) const fn take_wanted(&mut self) -> Option<Wanted> {
        self.wanted.take()
    }
}

/// What a bar's config, its output and its content's measure ask of its layer surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wanted {
    geometry: BarGeometry,
    layer: BarLayer,
}

impl Wanted {
    /// A surface placed and sized as `geometry` on `layer`.
    pub(super) const fn new(geometry: BarGeometry, layer: BarLayer) -> Self {
        Self { geometry, layer }
    }

    /// The geometry asked for.
    pub(super) const fn geometry(&self) -> BarGeometry {
        self.geometry
    }

    /// The layer asked for.
    pub(super) const fn layer(&self) -> BarLayer {
        self.layer
    }
}

/// Moves `bar` to the geometry of `wanted`, unless it has it. A hidden bar only records what is
/// wanted and sends nothing: the show applies it, once (see [`WaylandBar::adopt_recorded`]). A bar
/// whose size depends on runtime (`basis` is the geometry it would have with nothing measured) is
/// bounded in how many times in a row it changes size; a change of its config, its output or its
/// visibility gives the bound back.
pub(super) fn adopt_geometry(bar: &mut WaylandBar, wanted: Wanted, basis: Option<BarGeometry>) {
    if bar.visibility == Visibility::Hidden {
        bar.resize = ResizeState {
            budget: ResizeBudget::default(),
            wanted: Some(wanted),
            ..bar.resize
        };
        return;
    }
    if let Some(basis) = basis {
        bar.resize.budget.rebase(basis);
    }
    // The same size still waited for is not a new change.
    if bar.resize.waiting == Some(Waiting::Size(wanted.geometry)) {
        return;
    }
    let change = size_change(bar.resize.target(bar.geometry), wanted.geometry);
    let state = basis.map_or(BudgetState::Within, |_| bar.resize.budget.record(change));
    match (change, state) {
        (SizeChange::Unchanged, _) | (_, BudgetState::Held) => {}
        (SizeChange::Changed, BudgetState::Exhausted) => log_resize_bound(bar),
        (SizeChange::Changed, BudgetState::Within) => follow_geometry(bar, wanted.geometry),
    }
}

/// Whether going from `current` to `wanted` changes anything about the surface.
fn size_change(current: BarGeometry, wanted: BarGeometry) -> SizeChange {
    if current == wanted {
        SizeChange::Unchanged
    } else {
        SizeChange::Changed
    }
}

impl WaylandBar {
    /// Takes `thickness` as what the bar's root draws past it, which its last frame says: a
    /// shown bar asks for the surface that holds it at once, so that no frame waits for a
    /// render pass to be shown, and a hidden one records it for its show.
    pub(super) fn take_overhang(&mut self, thickness: u32) {
        if self.resize.overhang == thickness {
            return;
        }
        self.resize.overhang = thickness;
        self.canvas
            .set_overhang(self.geometry.overhang_of(thickness));
        if self.visibility == Visibility::Shown {
            let target = self.resize.target(self.geometry);
            follow_geometry(self, target.with_overhang(thickness));
            return;
        }
        let recorded = self
            .resize
            .wanted
            .unwrap_or_else(|| Wanted::new(self.geometry, self.layer));
        let geometry = recorded.geometry.with_overhang(thickness);
        self.resize.wanted = Some(Wanted::new(geometry, recorded.layer));
    }

    /// Applies what was recorded while the bar was hidden, its layer and its geometry, and says
    /// whether the size asked of the compositor changed, so a configure is owed before a buffer.
    pub(super) fn adopt_recorded(&mut self) -> SizeChange {
        let Some(wanted) = self.resize.take_wanted() else {
            return SizeChange::Unchanged;
        };
        self.move_to_layer(wanted.layer);
        if wanted.geometry == self.geometry {
            return SizeChange::Unchanged;
        }
        let asked = self.geometry.requested_size();
        reload_bar_geometry(self, wanted.geometry);
        if asked == wanted.geometry.requested_size() {
            SizeChange::Unchanged
        } else {
            SizeChange::Changed
        }
    }

    /// Moves the bar and its backdrop to `layer`, unless they are on it.
    pub(super) fn move_to_layer(&mut self, layer: BarLayer) {
        if self.layer == layer {
            return;
        }
        log_moving(self, layer);
        self.layer = layer;
        self.move_backdrop_to(layer_of(layer));
        self.layer_surface.set_layer(layer_of(layer));
        self.surface.commit();
    }
}

/// Logs that `bar` moves to `layer`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_moving(bar: &WaylandBar, layer: BarLayer) {
    debug!(
        "Moving bar on output {} to layer {layer:?}",
        bar.output_name
    );
}

/// Hot-reloads `bar` to `geometry`: its anchors, size, margins and zone go out together with one
/// commit, and the size asked for is noted until a configure confirms it.
pub(super) fn reload_bar_geometry(bar: &mut WaylandBar, geometry: BarGeometry) {
    log_reloading(bar);
    if bar.geometry.requested_size() != geometry.requested_size() {
        bar.unconfirmed.push(geometry.requested_size());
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
