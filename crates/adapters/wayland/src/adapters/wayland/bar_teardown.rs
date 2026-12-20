//! Taking bars down: a bar's popups and panels first, then its module surfaces, then its layer
//! surface, so nothing is left parented to a surface that is gone.
use super::floating_lifecycle::{TeardownCause, teardown_floating};
use super::state::WaylandState;
use super::types::WaylandBar;
use cranky_render::layout_engine::domain::FloatingKind;

impl WaylandState {
    /// Destroys every bar on output `output_name`, with what hangs off each of them.
    pub(super) fn destroy_bars_on(&mut self, output_name: &str) {
        while let Some(index) = self
            .bars
            .iter()
            .position(|bar| bar.output_name == output_name)
        {
            self.destroy_bar_at(index);
        }
    }

    /// Destroys every bar, last created first.
    pub(super) fn destroy_all_bars(&mut self) {
        while let Some(index) = self.bars.len().checked_sub(1) {
            self.destroy_bar_at(index);
        }
    }

    /// Destroys the bar at `index`: the popups and panels it owns on its output, the tooltip,
    /// then its module surfaces and its layer surface; its pointer routes go with it.
    fn destroy_bar_at(&mut self, index: usize) {
        if self.bars.get(index).is_none() {
            return;
        }
        self.close_floating_of(index);
        let mut bar = self.bars.remove(index);
        self.forget_backdrop_pointer(&bar);
        self.surface_to_id.remove(&bar.surface);
        for (_, mut module_surface) in bar.module_surfaces.drain() {
            self.surface_to_id.remove(&module_surface.surface);
            module_surface.release();
            module_surface.subsurface.destroy();
            module_surface.surface.destroy();
        }
        bar.fade.release();
        bar.layer_surface.destroy();
        bar.surface.destroy();
    }

    /// Forgets the pointer being over the backdrop of `bar`, which is about to be destroyed.
    fn forget_backdrop_pointer(&mut self, bar: &WaylandBar) {
        let on_backdrop = bar.backdrop.as_ref().is_some_and(|backdrop| {
            self.pointer_surface
                .as_ref()
                .is_some_and(|surface| backdrop.owns(surface))
        });
        if on_backdrop {
            self.pointer_surface = None;
        }
    }

    /// Closes the popups and panels the bar at `index` owns on its output, and the tooltip.
    pub(super) fn close_floating_of(&mut self, index: usize) {
        let Some(bar) = self.bars.get(index) else {
            return;
        };
        let owned: Vec<FloatingKind> = self
            .floating_surfaces
            .keys()
            .filter(|kind| is_owned_by(kind, bar))
            .cloned()
            .collect();
        for kind in owned {
            teardown_floating(self, &kind, TeardownCause::BarClosed);
        }
        teardown_floating(self, &FloatingKind::Tooltip, TeardownCause::OwnerClosed);
    }
}

/// Whether `kind` is a popup or panel owned by a module of `bar`, on `bar`'s output.
pub(super) fn is_owned_by(kind: &FloatingKind, bar: &WaylandBar) -> bool {
    let (FloatingKind::Popup(target) | FloatingKind::Panel(target)) = kind else {
        return false;
    };
    target.bar() == &bar.bar_name && target.monitor_id().as_str() == bar.output_name
}
