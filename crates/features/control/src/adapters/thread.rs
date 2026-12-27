//! The control socket served from a thread of its own, so a bar frozen in a script still answers
//! `module.stats`.
use super::connection::Channels;
use super::server::{ControlEndpoint, accept_loop};
use crate::domain::ControlRequest;
use crate::messages::ControlEvent;
use crate::stats::StatsSource;
use cranky_events::signals::SignalHub;
use std::sync::Arc;
use std::thread::JoinHandle;
use tokio::runtime::Builder;
use tokio::sync::{broadcast, mpsc, oneshot};
use tracing::error;

/// The thread that serves the control socket. Dropping it stops the thread, and with it the
/// socket and the lock go.
#[derive(Debug)]
pub struct ControlThread {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl ControlEndpoint {
    /// Serves the socket on a thread of its own with a runtime of its own: `module.stats` is
    /// answered there from `stats` and `notifications.*` by the service of `hub`, every other valid request goes to `requests` and every event
    /// sent on `events` to the clients subscribed to it.
    ///
    /// # Errors
    ///
    /// Returns the error of the operating system when the thread cannot be started.
    pub fn serve_on_thread(
        self,
        (requests, events): (
            mpsc::Sender<ControlRequest>,
            broadcast::Sender<ControlEvent>,
        ),
        (stats, hub): (Arc<dyn StatsSource>, Arc<SignalHub>),
    ) -> std::io::Result<ControlThread> {
        let channels = Channels::new(requests, events)
            .with_stats(stats)
            .with_notifications(hub);
        let (stop_tx, stop_rx) = oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("cranky-control".to_owned())
            .spawn(move || run(self, channels, stop_rx))?;
        Ok(ControlThread {
            stop: Some(stop_tx),
            thread: Some(thread),
        })
    }
}

impl Drop for ControlThread {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Runs the accept loop on a runtime of this thread until `stop` fires or is dropped.
fn run(endpoint: ControlEndpoint, channels: Channels, stop: oneshot::Receiver<()>) {
    let runtime = match Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(source) => {
            log_runtime_failed(&source);
            return;
        }
    };
    runtime.block_on(async {
        tokio::select! {
            () = accept_loop(endpoint, channels) => (),
            _ = stop => (),
        }
    });
}

/// Logs that the control thread could not build its runtime, so the bar has no control socket.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_runtime_failed(source: &std::io::Error) {
    error!("control socket: the thread's runtime could not start: {source}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::{ClientError, ControlPaths, request};
    use crate::domain::{ControlCommand, Reply};
    use crate::instances::Answer;
    use crate::stats::{ModuleEntry, ModuleState, StatsAnswer};
    use cranky_config::domain::Config;
    use cranky_env::domain::InstanceName;
    use cranky_test_utils::TestHome;

    /// Answers every request with the one module `main/clock`, in a stage for 4 seconds.
    struct Fixed;

    impl StatsSource for Fixed {
        fn stats(&self, name: Option<&str>) -> Reply {
            let entry = ModuleEntry::new("main/clock", ModuleState::InStage)
                .with_stage("script", 4000)
                .with_refresh(name.unwrap_or("all"), 1);
            Ok(Answer::Stats(StatsAnswer::new(vec![entry])))
        }
    }

    /// A bar served on a thread whose queue nobody reads, as a frozen runtime leaves it.
    fn frozen_bar(
        home: &TestHome,
    ) -> (ControlPaths, ControlThread, mpsc::Receiver<ControlRequest>) {
        let instance = InstanceName::parse("dev").unwrap();
        let paths = ControlPaths::new(home.xdg_runtime_dir(), &instance);
        let endpoint = ControlEndpoint::bind(&paths, &instance).unwrap();
        let (requests_tx, requests_rx) = mpsc::channel(4);
        let (events_tx, _events_rx) = broadcast::channel(4);
        let thread = endpoint
            .serve_on_thread(
                (requests_tx, events_tx),
                (Arc::new(Fixed), Arc::new(SignalHub::new(Config::default()))),
            )
            .unwrap();
        (paths, thread, requests_rx)
    }

    #[test]
    fn test_stats_is_answered_by_the_thread_while_the_bar_answers_nothing() {
        let home = TestHome::new("thread");
        let (paths, _thread, _queue) = frozen_bar(&home);

        let answer = request(
            &paths,
            &ControlCommand::ModuleStats(Some("clock".to_owned())),
        );

        let Ok(Answer::Stats(stats)) = answer else {
            panic!("no stats: {answer:?}");
        };
        let entry = stats.modules().first().unwrap();
        assert_eq!(entry.state(), &ModuleState::InStage);
        assert_eq!(
            (entry.stage(), entry.stage_age_ms()),
            (Some("script"), Some(4000))
        );
        assert_eq!(entry.refreshes().get("clock"), Some(&1));
    }

    #[test]
    fn test_any_other_command_still_waits_for_the_bar_and_times_out_busy() {
        let home = TestHome::new("thread");
        let (paths, _thread, queue) = frozen_bar(&home);

        let answer = request(&paths, &ControlCommand::ModuleInstances);

        let is_busy =
            matches!(&answer, Err(ClientError::Rejected(reply)) if reply.code() == "busy");
        assert!(is_busy, "{answer:?}");
        assert!(!queue.is_empty(), "the command was handed to the bar");
    }

    #[test]
    fn test_dropping_the_thread_stops_serving_and_frees_the_name() {
        let home = TestHome::new("thread");
        let (paths, thread, _queue) = frozen_bar(&home);
        assert!(paths.socket().exists());

        drop(thread);

        assert!(!paths.socket().exists());
        let instance = InstanceName::parse("dev").unwrap();
        assert!(ControlEndpoint::bind(&paths, &instance).is_ok());
    }
}
