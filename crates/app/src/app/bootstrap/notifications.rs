//! What turns `[notifications] enabled` into a running notification service: started and stopped
//! as the configuration says, whatever the modules subscribe to.
use std::convert::Infallible;
use std::sync::Arc;

use cranky_config::domain::{Config, Reception};
use cranky_events::signals::SignalHub;
use cranky_images::domain::shelf::PictureShelf;
use cranky_notifications::adapters::{
    NotificationService, NotificationThread, ZbusNotificationBus,
};
use cranky_store::adapters::FileStore;
use tokio::sync::watch;
use tracing::error;

/// The service, running while the configuration asks for it: `T` is what runs it, stopped when
/// dropped, and `S` starts one.
#[derive(Debug)]
pub(super) struct Switch<T, S> {
    config_rx: watch::Receiver<Config>,
    start: S,
    running: Option<T>,
}

/// The switch of the bar, which runs the service of the session bus on a thread of its own and
/// publishes to `hub`, and keeps do not disturb in `store`.
pub(super) fn of_session(
    hub: &Arc<SignalHub>,
    shelf: PictureShelf,
    store: Arc<FileStore>,
) -> Switch<NotificationThread, impl FnMut() -> std::io::Result<NotificationThread> + use<>> {
    let config_rx = hub.config_rx();
    let hub = Arc::clone(hub);
    Switch::new(config_rx, move || {
        let bus = ZbusNotificationBus::new(shelf.clone());
        let service = NotificationService::new(Box::new(bus), &hub, store.as_ref());
        NotificationThread::spawn(service)
    })
}

impl<T, S: FnMut() -> std::io::Result<T>> Switch<T, S> {
    /// A switch that has already done what the configuration says now.
    pub(super) fn new(config_rx: watch::Receiver<Config>, start: S) -> Self {
        let mut switch = Self {
            config_rx,
            start,
            running: None,
        };
        switch.apply();
        switch
    }

    /// Starts or stops the service whenever the configuration changes, for as long as it is
    /// polled; dropping the switch stops what runs.
    pub(super) async fn follow(mut self) -> Infallible {
        while self.config_rx.changed().await.is_ok() {
            self.apply();
        }
        std::future::pending().await
    }

    fn apply(&mut self) {
        let reception = self.config_rx.borrow_and_update().notifications().enabled();
        match reception {
            Reception::Enabled if self.running.is_none() => self.turn_on(),
            Reception::Disabled => self.running = None,
            Reception::Enabled => {}
        }
    }

    fn turn_on(&mut self) {
        match (self.start)() {
            Ok(running) => self.running = Some(running),
            Err(error) => log_not_started(&error),
        }
    }
}

/// Logs that the service has no thread to run on.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_not_started(error: &std::io::Error) {
    error!("Notifications are unavailable: {error}");
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// How many services were started and stopped.
    #[derive(Clone, Default)]
    struct Count {
        started: Arc<AtomicUsize>,
        stopped: Arc<AtomicUsize>,
    }

    struct Running(Count);

    impl Drop for Running {
        fn drop(&mut self) {
            self.0.stopped.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl Count {
        fn starter(&self) -> impl FnMut() -> std::io::Result<Running> + use<> {
            let count = self.clone();
            move || Ok(count.start())
        }

        fn start(&self) -> Running {
            self.started.fetch_add(1, Ordering::SeqCst);
            Running(self.clone())
        }

        fn seen(&self) -> (usize, usize) {
            let started = self.started.load(Ordering::SeqCst);
            (started, self.stopped.load(Ordering::SeqCst))
        }
    }

    fn config(table: &str) -> Config {
        Config::default().with_notifications(toml::from_str(table).unwrap())
    }

    /// A switch over a configuration that starts as `table`.
    fn switch(
        table: &str,
        count: &Count,
    ) -> (
        watch::Sender<Config>,
        Switch<Running, impl FnMut() -> std::io::Result<Running> + use<>>,
    ) {
        let (config_tx, config_rx) = watch::channel(config(table));
        (config_tx, Switch::new(config_rx, count.starter()))
    }

    /// What `count` saw after the configuration changed to each of `tables`, one at a time.
    async fn followed(table: &str, tables: &[&str]) -> (Count, Vec<(usize, usize)>) {
        let count = Count::default();
        let (config_tx, switch) = switch(table, &count);
        let following = tokio::spawn(switch.follow());
        let mut seen = Vec::new();
        for table in tables {
            config_tx.send_replace(config(table));
            tokio::task::yield_now().await;
            seen.push(count.seen());
        }
        following.abort();
        let _ = following.await;
        (count, seen)
    }

    #[test]
    fn test_a_service_starts_at_once_only_when_enabled() {
        let enabled = Count::default();
        let _running = switch("enabled = true", &enabled);
        assert_eq!(enabled.seen(), (1, 0));
        let disabled = Count::default();
        let _idle = switch("enabled = false", &disabled);
        assert_eq!(disabled.seen(), (0, 0));
    }

    #[test]
    fn test_each_turn_off_and_on_stops_one_and_starts_another() {
        let enabled = "enabled = true";
        let disabled = "enabled = false";
        let changes = [enabled, disabled, enabled];
        let (count, seen) = cranky_test_utils::block_on(followed(disabled, &changes));
        assert_eq!(seen, [(1, 0), (1, 1), (2, 1)]);
        assert_eq!(count.seen(), (2, 2), "dropping the switch stops what runs");
    }

    #[test]
    fn test_another_change_starts_and_stops_nothing() {
        let slower = "enabled = true\ntimeout_ms = 9000";
        let (_count, seen) = cranky_test_utils::block_on(followed("enabled = true", &[slower]));
        assert_eq!(seen, [(1, 0)]);
    }

    #[test]
    fn test_a_service_that_cannot_start_is_tried_again_at_the_next_change() {
        let tries = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&tries);
        let (config_tx, config_rx) = watch::channel(config("enabled = true"));
        let mut switch = Switch::new(config_rx, move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Err::<(), _>(std::io::Error::other("no thread"))
        });
        config_tx.send_replace(config("enabled = true"));
        switch.apply();
        assert_eq!(tries.load(Ordering::SeqCst), 2);
    }
}
