//! Brings the state back in line with the window manager, and publishes it to the hub.
use super::backoff::ResyncBackoff;
use super::{
    EventBatch, LineOutcome, log_forced_resync, log_inconsistent_state, log_initial_fetch_failed,
    log_resync_failed, log_resync_recovered, log_resync_skipped,
};
use crate::features::workspaces::adapters::inconsistency::{
    StateInconsistency, find_state_inconsistencies,
};
use crate::features::workspaces::ports::{WindowManagerError, WindowManagerPort};
use crate::shared::events::signals::HyprlandState;
use std::collections::BTreeMap;
use tokio::sync::watch;

/// Resyncs the state from the window manager when a batch leaves it inconsistent or asks for
/// it, backing off while the window manager's state query keeps failing.
pub(super) struct Resyncer<'a, P> {
    adapter: &'a P,
    backoff: ResyncBackoff,
}

impl<'a, P: WindowManagerPort> Resyncer<'a, P> {
    pub(super) const fn new(adapter: &'a P) -> Self {
        Self {
            adapter,
            backoff: ResyncBackoff::new(),
        }
    }

    /// Resyncs `current_state` if `batch` calls for it. A batch that forces a resync always
    /// attempts one and starts the backoff over; any other waits out the backoff.
    pub(super) fn check(&mut self, current_state: &mut HyprlandState, batch: &EventBatch) {
        let inconsistencies = find_state_inconsistencies(current_state);
        let forced = batch.outcome == LineOutcome::AppliedNeedsResync;
        if !forced && inconsistencies.is_empty() {
            return;
        }
        if forced {
            self.backoff.restart();
        } else if !self.backoff.permits() {
            log_resync_skipped();
            return;
        }
        self.announce(&inconsistencies, batch);
        self.resync(current_state);
    }

    /// Logs why a resync runs; an inconsistency only the first time, not on each retry.
    fn announce(&self, inconsistencies: &[StateInconsistency], batch: &EventBatch) {
        if inconsistencies.is_empty() {
            log_forced_resync(&batch.events);
        } else if !self.backoff.is_failing() {
            log_inconsistent_state(inconsistencies, &batch.events);
        }
    }

    /// Replaces `current_state` with the window manager's, or schedules the next attempt and
    /// logs why it could not, unless that is the error already logged.
    fn resync(&mut self, current_state: &mut HyprlandState) {
        match self.adapter.get_state() {
            Ok((workspaces, monitors, focused)) => {
                *current_state = HyprlandState::new(workspaces, monitors, focused);
                self.note_success();
            }
            Err(error) => self.note_failure(&error),
        }
    }

    fn note_success(&mut self) {
        if self.backoff.record_success() {
            log_resync_recovered();
        }
    }

    fn note_failure(&mut self, error: &WindowManagerError) {
        if self.backoff.record_failure(&error.to_string()) {
            log_resync_failed(error);
        }
    }
}

pub(super) fn fetch_initial_state<P: WindowManagerPort>(
    adapter: &P,
    hypr_tx: &watch::Sender<HyprlandState>,
) -> HyprlandState {
    match adapter.get_state() {
        Ok((workspaces, monitors, focused)) => {
            let state = HyprlandState::new(workspaces, monitors, focused);
            publish_if_changed(hypr_tx, &state);
            state
        }
        Err(error) => {
            log_initial_fetch_failed(&error);
            HyprlandState::new(BTreeMap::new(), BTreeMap::new(), None)
        }
    }
}

/// Sends `state` to the hub unless the hub already holds an equal one.
pub(super) fn publish_if_changed(hypr_tx: &watch::Sender<HyprlandState>, state: &HyprlandState) {
    if *hypr_tx.borrow() != *state {
        let _ = hypr_tx.send(state.clone());
    }
}
