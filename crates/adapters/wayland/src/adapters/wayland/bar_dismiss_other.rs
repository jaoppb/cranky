//! `click_other_bar`: a press on a surface of one cranky bar (the bar, a module of it, a popup of
//! it) dismisses the other bars of its output that list it. The press still lands on the bar it
//! hit, so a toggle button of a bar closed this way toggles it, and does not reopen it: the
//! dismissal waits for the click that follows the press (the press's own action) and then for
//! `SETTLE`, so the action of a module has reached the app first and a bar it already hid is not
//! hidden twice.

use super::bar_dismiss::{close_popups_of, owning_bar};
use super::state::WaylandState;
use cranky_config::domain::{DismissTrigger, Visibility};
use cranky_events::signals::BarSite;
use cranky_primitives::MonitorId;
use cranky_render::vdom::domain::UiCommand;
use std::time::Duration;
use tokio::sync::mpsc::Sender;
use wayland_client::protocol::wl_surface::WlSurface;

/// How long after the click the bar is asked to hide, for the module's action to reach the app.
const SETTLE: Duration = Duration::from_millis(100);

impl WaylandState {
    /// Notes the press on `surface`: the bars to dismiss once its click has run, which are the
    /// other shown bars of the output of the bar `surface` belongs to that list `click_other_bar`.
    /// A press on no bar of ours notes none.
    pub(super) fn note_press_on_bar(&mut self, surface: &WlSurface) {
        let sites = owning_bar(self, surface)
            .map_or_else(Vec::new, |owner| self.bars_to_dismiss_for(owner));
        self.pointer_grab.note_dismissals(sites);
    }

    /// The sites of the shown bars of the output of the bar at `owner`, other than it, that list
    /// `click_other_bar` as they resolve on that output now.
    fn bars_to_dismiss_for(&self, owner: usize) -> Vec<BarSite> {
        let Some(output) = self.bars.get(owner).map(|bar| bar.output_name.clone()) else {
            return Vec::new();
        };
        let sites = self
            .bars
            .iter()
            .enumerate()
            .filter(|(index, bar)| *index != owner && bar.output_name == output)
            .filter(|(_, bar)| bar.visibility == Visibility::Shown)
            .map(|(_, bar)| BarSite::new(bar.bar_name.clone(), MonitorId::new(&bar.output_name)));
        sites
            .filter(|site| self.dismisses_on(site, DismissTrigger::ClickOtherBar))
            .collect()
    }

    /// Dismisses the bars the last press noted, now that its click was sent: a bar's open popups
    /// close first, and a bar with none is asked to hide after `SETTLE`.
    pub(super) fn dismiss_noted_bars(&mut self) {
        for site in self.pointer_grab.take_dismissals() {
            self.dismiss_site(site);
        }
    }

    /// Closes the popups of the bar at `site`, or asks for it to be hidden when it has none.
    fn dismiss_site(&mut self, site: BarSite) {
        let Some(index) = self.bar_position(site.bar(), site.output().as_str()) else {
            return;
        };
        if close_popups_of(self, index) {
            return;
        }
        if let Some(ui_tx) = self.ui_tx.clone() {
            hide_after_settle(ui_tx, site);
        }
    }
}

/// Asks the app, in a task of its own, to hide the bar at `site` once `SETTLE` has passed. A bar
/// the click already hid stays hidden: hiding it again changes nothing.
fn hide_after_settle(ui_tx: Sender<UiCommand>, site: BarSite) {
    tokio::spawn(async move {
        tokio::time::sleep(SETTLE).await;
        let _ = ui_tx.send(UiCommand::HideBar(site)).await;
    });
}
