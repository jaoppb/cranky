//! The task that owns the recorder: it waits for the timer, a configuration change or the
//! request to finish, and runs each job on a blocking worker.
use super::job::{Job, Report};
use super::moment::Moment;
use super::recorder::{Notice, Recorder};
use crate::app::bootstrap::prepare_state_dir;
use cranky_config::domain::Config;
use cranky_env::domain::AppEnvironment;
use cranky_module_runtime::domain::stats::StatsTable;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;
use tracing::{info, warn};

/// What the task wakes up for.
enum Event {
    Timer,
    Config,
    Finish,
}

/// The running recorder: asks it to finish and waits for it.
#[derive(Debug)]
pub(in crate::app) struct RecorderHandle {
    finish: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl RecorderHandle {
    /// Asks the recorder to write the partial interval and stop, and returns when it has.
    pub(in crate::app) async fn finish(self) {
        // A task that already ended has nothing to answer, and has nothing left to write.
        let _ = self.finish.send(());
        let _ = self.task.await;
    }
}

/// Starts the recorder on the current runtime. It records while `[stats] record` is true in the
/// configuration `config` holds, and follows every change of it.
pub(in crate::app) fn spawn(
    table: Arc<StatsTable>,
    env: Arc<AppEnvironment>,
    config: watch::Receiver<Config>,
) -> RecorderHandle {
    let (finish, finish_requested) = oneshot::channel();
    let task = Task {
        recorder: Recorder::new(table),
        env,
        config,
    };
    RecorderHandle {
        finish,
        task: tokio::spawn(task.run(finish_requested)),
    }
}

struct Task {
    recorder: Recorder,
    env: Arc<AppEnvironment>,
    config: watch::Receiver<Config>,
}

impl Task {
    async fn run(mut self, mut finish: oneshot::Receiver<()>) {
        self.reconfigure().await;
        loop {
            match self.next_event(&mut finish).await {
                Event::Timer => self.tick().await,
                Event::Config => self.reconfigure().await,
                Event::Finish => break,
            }
        }
        let job = self.recorder.finish(Moment::now());
        self.execute(job).await;
    }

    async fn next_event(&mut self, finish: &mut oneshot::Receiver<()>) -> Event {
        let due = self.recorder.wake_at();
        tokio::select! {
            () = wait_until(due) => Event::Timer,
            () = config_changed(&mut self.config) => Event::Config,
            _ = finish => Event::Finish,
        }
    }

    async fn tick(&mut self) {
        let job = self.recorder.tick(Moment::now());
        self.execute(job).await;
    }

    async fn reconfigure(&mut self) {
        let stats = *self.config.borrow_and_update().stats();
        let job = self.recorder.configure(stats, Moment::now());
        self.execute(job).await;
    }

    /// Runs `job` on a blocking worker, so no file call runs on the bar's thread, and settles
    /// its report; a worker that panicked is a failed write.
    async fn execute(&mut self, job: Option<Job>) {
        let Some(job) = job else {
            return;
        };
        let role = job.role();
        let env = Arc::clone(&self.env);
        let report = tokio::task::spawn_blocking(move || work_in(&env, &job))
            .await
            .unwrap_or_else(|error| Report::failed_to_run(role, error.to_string()));
        for notice in self.recorder.settled(report, Moment::now()) {
            tell(&notice);
        }
    }
}

/// Makes sure the state directory is there and runs `job` in it.
pub(super) fn work_in(env: &AppEnvironment, job: &Job) -> Report {
    match prepare_state_dir(env) {
        Ok(directory) => job.run(&directory),
        Err(error) => job.failed(error.to_string()),
    }
}

/// Sleeps until `due`; forever when there is none.
async fn wait_until(due: Option<Instant>) {
    match due {
        Some(moment) => tokio::time::sleep_until(tokio::time::Instant::from_std(moment)).await,
        None => std::future::pending().await,
    }
}

/// Resolves when the configuration changes; forever when its sender is gone.
async fn config_changed(config: &mut watch::Receiver<Config>) {
    if config.changed().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Logs what `notice` says, at the level it deserves.
fn tell(notice: &Notice) {
    match notice {
        Notice::WriteFailed {
            error,
            retry_in: Some(wait),
        } => log_paused(error, *wait),
        Notice::WriteFailed {
            error,
            retry_in: None,
        } => log_write_failed(error),
        Notice::Recovered => log_recovered(),
        Notice::PruneFailed(error) => log_prune_failed(error),
    }
}

/// Logs a warning that the stats could not be written and that recording pauses for `wait`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_paused(error: &str, wait: Duration) {
    warn!(
        "Cannot record stats: {error}; recording pauses for {} s and tries again",
        wait.as_secs()
    );
}

/// Logs a warning that the stats could not be written.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_write_failed(error: &str) {
    warn!("Cannot record stats: {error}");
}

/// Logs that recording works again after a pause.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_recovered() {
    info!("Stats recording works again");
}

/// Logs a warning that the old stats files could not all be deleted.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_prune_failed(error: &str) {
    warn!("Cannot delete the old stats files: {error}");
}
