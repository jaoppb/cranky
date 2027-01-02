//! Resizes held until their content is painted. A surface on screen that wants another size keeps
//! its old one while every module of it renders and answers, in the same rounds as a held show,
//! and the display server then sends the size and the frames painted for it together.

use super::{Holds, Kind};
use crate::app::state::CrankyApp;
use cranky_config::domain::Visibility;
use cranky_events::signals::BarSite;
use cranky_wayland::ports::{DisplayServerPort, SurfaceWait};

impl Holds {
    /// Holds the resize `wait` reports, joining the one its surface has: a site or a size the
    /// hold did not know counts as a change in its round.
    fn follow(&mut self, wait: &SurfaceWait) {
        let bar = wait.site().bar().clone();
        if self.hold((bar.clone(), Kind::Resize), (wait.site(), wait.size())) {
            self.note_change(&bar);
        }
    }
}

impl<
    R: cranky_module_runtime::ports::ModuleRegistryPort<F, LS, DS, US, Snd> + 'static,
    F: cranky_canvas::ports::canvas::CanvasFactory + 'static,
    LS: cranky_module_runtime::ports::LayoutEventSender + 'static,
    DS: cranky_render::layout_engine::domain::DisplayCommandSender + 'static,
    US: cranky_render::vdom::domain::UiCommandSender + 'static,
    Snd: cranky_module_runtime::ports::LayoutSender + 'static,
> CrankyApp<R, F, LS, DS, US, Snd>
{
    /// Holds every surface the display server says waits to resize, but for one published
    /// hidden since: the display server has yet to read that.
    pub(super) fn follow_waits(&mut self, display: &impl DisplayServerPort) {
        let published = self.hub().bars_rx().borrow().clone();
        let hidden = |site: &BarSite| {
            let state = published.get(site);
            state.is_some_and(|state| state.visibility() == Visibility::Hidden)
        };
        let waits = display.waiting_surfaces().into_iter();
        for wait in waits.filter(|wait| !hidden(wait.site())) {
            self.holds.follow(&wait);
        }
    }
}

/// Has the display server resize the surfaces of `sites`, warning when it cannot.
pub(super) fn release_resizes(sites: &[BarSite], display: &mut impl DisplayServerPort) {
    if sites.is_empty() {
        return;
    }
    if let Err(error) = display.release_surfaces(sites) {
        log_release_failed(&error);
    }
}

/// Warns that a held resize could not be sent. Kept out of line to keep its caller under
/// `cognitive_complexity`.
fn log_release_failed(error: &cranky_wayland::ports::DisplayServerError) {
    tracing::warn!(%error, "Failed to resize a surface");
}
