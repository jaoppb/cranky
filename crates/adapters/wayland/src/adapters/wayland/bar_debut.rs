//! The popups and panels a module asks of a surface still waiting for its first map. Its owner
//! asks once, when it first renders, so they are kept and opened with the surface's first buffer.
use super::bar_canvas::BarCanvas;
use super::floating_surface::show_floating;
use super::state::WaylandState;
use super::types::{Resume, WaylandBar};
use cranky_config::domain::Visibility;
use cranky_render::layout_engine::domain::{FloatingKind, ShowFloating};
use wayland_client::QueueHandle;

/// Whether a surface still has its first map to make, and what waits for it.
#[derive(Debug, Default)]
pub(super) enum Debut {
    /// The surface was mapped, or is not to be shown from the start.
    #[default]
    Over,
    /// It is to be shown, and these wait for it.
    Awaited(Vec<ShowFloating>),
}

impl Debut {
    /// The debut of a surface that is to be shown from the start.
    pub(super) const fn awaited() -> Self {
        Self::Awaited(Vec::new())
    }

    /// Drops the request for `kind`, which its owner closed.
    pub(super) fn forget(&mut self, kind: &FloatingKind) {
        if let Self::Awaited(waiting) = self {
            waiting.retain(|request| request.kind() != kind);
        }
    }
}

impl BarCanvas {
    /// This canvas of a surface that is `first` from the start: a shown one has a debut to make.
    pub(super) fn expecting(mut self, first: Visibility) -> Self {
        if first == Visibility::Shown {
            self.debut = Debut::awaited();
        }
        self
    }
}

impl WaylandBar {
    /// Whether the surface has no buffer yet to open a popup over.
    fn is_unmapped(&self) -> bool {
        self.visibility == Visibility::Hidden || self.resume != Resume::Nothing
    }
}

impl WaylandState {
    /// Keeps `request` when its surface awaits its first map, and gives it back otherwise.
    pub(super) fn keep_for_debut(&mut self, request: ShowFloating) -> Option<ShowFloating> {
        let (FloatingKind::Popup(target) | FloatingKind::Panel(target)) = request.kind() else {
            return Some(request);
        };
        let index = self.bar_position(target.bar(), target.monitor_id().as_str());
        let Some(bar) = index.and_then(|index| self.bars.get_mut(index)) else {
            return Some(request);
        };
        if !bar.is_unmapped() {
            return Some(request);
        }
        let Debut::Awaited(waiting) = &mut bar.canvas.debut else {
            return Some(request);
        };
        waiting.retain(|kept| kept.kind() != request.kind());
        waiting.push(request);
        None
    }

    /// Opens what waited for the first map of the surface at `index`, which has now made it.
    pub(super) fn open_debut(&mut self, index: usize, queue_handle: &QueueHandle<Self>) {
        let Some(bar) = self.bars.get_mut(index) else {
            return;
        };
        let Debut::Awaited(waiting) = std::mem::take(&mut bar.canvas.debut) else {
            return;
        };
        for request in waiting {
            self.open_waiting(queue_handle, request);
        }
    }

    fn open_waiting(&mut self, queue_handle: &QueueHandle<Self>, request: ShowFloating) {
        if let Err(error) = show_floating(self, queue_handle, request) {
            log_not_opened(&error);
        }
    }
}

/// Logs that a popup or panel that waited for its surface could not be opened. Kept out of line
/// to keep its caller under `cognitive_complexity`.
fn log_not_opened(error: &crate::ports::DisplayServerError) {
    tracing::error!(
        ?error,
        "could not open what waited for the surface's first map"
    );
}
