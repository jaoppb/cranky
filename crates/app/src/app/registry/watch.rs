//! The watcher that tells the app when a module's actor task panicked.

use cranky_module_runtime::ports::ModulePanic;
use cranky_primitives::ModuleId;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::{AbortHandle, JoinHandle};

/// Waits on `task`, the actor of module `id`, and reports it on `reports` when it ended in a
/// panic; a task that ended normally or was aborted reports nothing. Returns the handle that
/// aborts the task, since the watcher owns the task's join handle.
pub(super) fn watch(
    id: ModuleId,
    task: JoinHandle<()>,
    reports: UnboundedSender<ModulePanic>,
) -> AbortHandle {
    let abort = task.abort_handle();
    tokio::spawn(async move {
        let Err(error) = task.await else {
            return;
        };
        if !error.is_panic() {
            return;
        }
        let message = message_of(error.into_panic().as_ref());
        let _ = reports.send(ModulePanic::new(id, message));
    });
    abort
}

/// The text a panic payload carries: the message of `panic!` with a literal or a format string.
fn message_of(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(ToString::to_string)
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "the panic carried no text".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> ModuleId {
        ModuleId::new(7)
    }

    fn panics_with_text() {
        std::panic::panic_any(String::from("boom"));
    }

    #[test]
    fn test_a_panicking_task_is_reported_with_its_message() {
        cranky_test_utils::block_on(async {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let _ = watch(id(), tokio::task::spawn_blocking(panics_with_text), tx);
            let report = rx.recv().await.expect("a report");
            assert_eq!(report.id(), id());
            assert_eq!(report.message(), "boom");
        });
    }

    #[test]
    fn test_a_task_that_ended_normally_reports_nothing() {
        cranky_test_utils::block_on(async {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let _ = watch(id(), tokio::spawn(std::future::ready(())), tx);
            assert!(rx.recv().await.is_none());
        });
    }

    #[test]
    fn test_an_aborted_task_reports_nothing() {
        cranky_test_utils::block_on(async {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let task = tokio::spawn(std::future::pending::<()>());
            watch(id(), task, tx).abort();
            assert!(rx.recv().await.is_none());
        });
    }
}
