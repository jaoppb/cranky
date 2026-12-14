//! The brightness service: publishes the level of each backlight to the hub and carries out the
//! requests modules make to change it.
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Notify, mpsc, watch};

use cranky_events::signals::SignalHub;
use cranky_events::state::brightness::{BrightnessRequest, BrightnessState, MonitorBrightness};

use crate::domain::{Backlight, assign};
use crate::ports::{BacklightSource, BacklightWriter};

/// How often the backlights are read when nothing woke the service, for the drivers whose changes
/// the kernel does not announce.
const POLL: Duration = Duration::from_secs(2);

/// Keeps the hub's brightness state current and writes the levels modules ask for.
pub struct BrightnessService {
    source: Arc<dyn BacklightSource>,
    writer: Arc<dyn BacklightWriter>,
    state_tx: watch::Sender<BrightnessState>,
}

impl std::fmt::Debug for BrightnessService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BrightnessService")
            .field("state_tx", &self.state_tx)
            .finish_non_exhaustive()
    }
}

impl BrightnessService {
    /// A service that reads from `source`, writes through `writer` and publishes to `hub`.
    #[must_use]
    pub fn new(
        (source, writer): (Arc<dyn BacklightSource>, Arc<dyn BacklightWriter>),
        hub: &SignalHub,
    ) -> Self {
        Self {
            source,
            writer,
            state_tx: hub.brightness_tx(),
        }
    }

    /// Publishes the brightness now, then serves `requests` and republishes whenever `changed`
    /// wakes it or the poll interval passes, until the requests channel closes.
    pub async fn run(
        self,
        mut requests: mpsc::UnboundedReceiver<BrightnessRequest>,
        changed: Arc<Notify>,
    ) {
        self.publish().await;
        let mut ticker = tokio::time::interval(POLL);
        ticker.tick().await;
        while let Some(wake) = next_wake((&mut requests, &changed), &mut ticker).await {
            self.serve(wake).await;
        }
    }

    /// Carries out what `wake` asks, then publishes what the backlights read now.
    async fn serve(&self, wake: Wake) {
        if let Wake::Request(request) = wake {
            self.apply(&request).await;
        }
        self.publish().await;
    }

    /// The backlights of the machine under the output each lights.
    async fn assigned(&self) -> BTreeMap<String, Backlight> {
        let backlights = self.source.backlights().await;
        assign(backlights, &self.source.outputs().await)
    }

    /// Writes the level `request` asks for to the backlight of its monitor, logging a monitor
    /// without one and a write that fails.
    async fn apply(&self, request: &BrightnessRequest) {
        let assigned = self.assigned().await;
        let Some(backlight) = assigned.get(request.monitor()) else {
            log_no_backlight(request.monitor());
            return;
        };
        let percent = request.change().target_from(backlight.percent());
        let level = backlight.level_for(percent);
        if let Err(error) = self.writer.write(backlight.name(), level).await {
            log_write_failed(request.monitor(), &error);
        }
    }

    /// Publishes the brightness read now, waking modules only when it differs from the published.
    async fn publish(&self) {
        let monitors = self
            .assigned()
            .await
            .into_iter()
            .map(|(output, backlight)| {
                let brightness = MonitorBrightness::new(backlight.percent(), backlight.name());
                (output, brightness)
            })
            .collect();
        let state = BrightnessState::new(monitors);
        replace_if_changed(&self.state_tx, state);
    }
}

/// Publishes `state`, waking the modules only when it differs from the published one.
fn replace_if_changed(tx: &watch::Sender<BrightnessState>, state: BrightnessState) {
    tx.send_if_modified(|current| {
        if *current == state {
            return false;
        }
        *current = state;
        true
    });
}

/// What woke the service.
enum Wake {
    /// A module asked to change a brightness.
    Request(BrightnessRequest),
    /// The kernel announced a change, or the poll interval passed.
    Reread,
}

/// Waits for the next thing to do, and `None` once no module can send requests any more.
async fn next_wake(
    (requests, changed): (&mut mpsc::UnboundedReceiver<BrightnessRequest>, &Notify),
    ticker: &mut tokio::time::Interval,
) -> Option<Wake> {
    tokio::select! {
        request = requests.recv() => request.map(Wake::Request),
        _ = ticker.tick() => Some(Wake::Reread),
        () = changed.notified() => Some(Wake::Reread),
    }
}

/// Logs that a request names a monitor with no backlight.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_no_backlight(monitor: &str) {
    tracing::warn!("Brightness requested for {monitor}, which has no backlight");
}

/// Logs that the level for `monitor` could not be written.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_write_failed(monitor: &str, error: &crate::ports::BrightnessError) {
    tracing::error!("Setting the brightness of {monitor} failed: {error}");
}

#[cfg(test)]
mod tests;
