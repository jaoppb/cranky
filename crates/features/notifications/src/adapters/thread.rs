//! The notification service on a thread of its own with a runtime of its own, so a script that
//! does not return never delays an answer to an app.
use std::thread::JoinHandle;

use tokio::runtime::Builder;
use tokio::sync::oneshot;

use super::NotificationService;

/// The thread that serves notifications. Dropping it stops the service, which closes what is open
/// and gives the name up, and waits for the thread.
#[derive(Debug)]
pub struct NotificationThread {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl NotificationThread {
    /// Runs `service` on a new thread.
    ///
    /// # Errors
    ///
    /// Returns the error of the operating system when the thread cannot be started.
    pub fn spawn(service: NotificationService) -> std::io::Result<Self> {
        let (stop, stopped) = oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("cranky-notifications".to_owned())
            .spawn(move || run(service, stopped))?;
        Ok(Self {
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

impl Drop for NotificationThread {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Serves until `stopped` resolves, on a runtime that lives as long as the thread.
fn run(service: NotificationService, stopped: oneshot::Receiver<()>) {
    let runtime = match Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => return log_no_runtime(&error),
    };
    runtime.block_on(service.run(async move {
        let _ = stopped.await;
    }));
}

/// Logs that the thread has no runtime to serve on.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_no_runtime(error: &std::io::Error) {
    tracing::error!("Notifications are unavailable: {error}");
}
