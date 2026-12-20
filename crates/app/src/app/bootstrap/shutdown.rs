//! The stop of the bar: a thread that listens for SIGTERM, SIGINT and SIGHUP, asks the bar to
//! stop on the first one, and ends the process itself when the bar does not go in time, so a bar
//! frozen in a script still dies to `pkill`, `systemctl stop` and Ctrl-C.

use super::BootError;
use std::time::Duration;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

/// How long the bar has to stop after the first signal before the process is ended.
const DEADLINE: Duration = Duration::from_secs(3);

/// How long after the first signal a second one is discarded, so a service manager that signals
/// twice does not force every stop.
const GRACE: Duration = Duration::from_millis(500);

/// The bit of SIGHUP in the `SigIgn` mask of `/proc/self/status`: signal `n` is bit `n - 1`.
const SIGHUP_BIT: u64 = 1;

/// A signal that asks the bar to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StopSignal {
    /// SIGTERM, what `systemctl stop` and `pkill` send.
    Term,
    /// SIGINT, Ctrl-C in a terminal.
    Interrupt,
    /// SIGHUP, a closed terminal.
    HangUp,
}

impl StopSignal {
    /// The name the log gives the signal.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Term => "SIGTERM",
            Self::Interrupt => "SIGINT",
            Self::HangUp => "SIGHUP",
        }
    }
}

/// The rules of the deadline: when to give up waiting, and what ending the process is.
struct Watchdog<Notify, Force> {
    deadline: Duration,
    grace: Duration,
    notify: Notify,
    force: Force,
}

impl<Notify: FnOnce(StopSignal), Force: FnOnce()> Watchdog<Notify, Force> {
    /// Waits for the first of `signals` and passes it to `notify`; then calls `force` once the
    /// deadline has passed, or at once on a signal at or after the grace period, and never when
    /// no signal comes or the channel closes before one.
    async fn run(self, mut signals: mpsc::UnboundedReceiver<StopSignal>) {
        let Some(first) = signals.recv().await else {
            return;
        };
        let started = Instant::now();
        (self.notify)(first);
        let deadline = after(started, self.deadline);
        until_forced(&mut signals, deadline, after(started, self.grace)).await;
        (self.force)();
    }
}

/// `instant` plus `span`, or `instant` itself when that overflows.
fn after(instant: Instant, span: Duration) -> Instant {
    instant.checked_add(span).unwrap_or(instant)
}

/// Waits for the moment the process must end: `deadline`, or the first signal of `signals` at or
/// after `grace_ends`; a signal before it is discarded.
async fn until_forced(
    signals: &mut mpsc::UnboundedReceiver<StopSignal>,
    deadline: Instant,
    grace_ends: Instant,
) {
    let wait = tokio::time::sleep_until(deadline);
    tokio::pin!(wait);
    loop {
        tokio::select! {
            () = &mut wait => return,
            signal = signals.recv() => {
                if signal.is_none() {
                    wait.await;
                    return;
                }
                if Instant::now() >= grace_ends {
                    return;
                }
            }
        }
    }
}

/// Registers the stop signals, then starts the thread that enforces the deadline. The returned
/// receiver resolves with the first signal; it errors when the thread is gone, which is not a
/// stop.
///
/// Registration happens here, on the calling thread, so the handlers are in place before
/// anything else boots, and a failure is a boot failure.
///
/// # Errors
///
/// Returns [`BootError::Signals`] when the thread's runtime, a signal registration or the thread
/// cannot be set up.
pub(super) fn install() -> Result<oneshot::Receiver<StopSignal>, BootError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(BootError::Signals)?;
    let listeners = {
        let _entered = runtime.enter();
        register()?
    };
    let (stop_tx, stop_rx) = oneshot::channel();
    std::thread::Builder::new()
        .name("cranky-signals".to_string())
        .spawn(move || runtime.block_on(enforce(listeners, stop_tx)))
        .map_err(BootError::Signals)?;
    Ok(stop_rx)
}

/// Registers SIGTERM and SIGINT, and SIGHUP unless the bar inherited it ignored.
fn register() -> Result<Vec<(StopSignal, Signal)>, BootError> {
    let mut listeners = vec![
        (StopSignal::Term, listen(SignalKind::terminate())?),
        (StopSignal::Interrupt, listen(SignalKind::interrupt())?),
    ];
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    if hangup_is_wanted(&status) {
        listeners.push((StopSignal::HangUp, listen(SignalKind::hangup())?));
    }
    Ok(listeners)
}

/// Registers one signal on the current runtime.
fn listen(kind: SignalKind) -> Result<Signal, BootError> {
    signal(kind).map_err(BootError::Signals)
}

/// Whether SIGHUP is to stop the bar: not when `status`, the text of `/proc/self/status`, says
/// it was inherited ignored (`nohup cranky &`), nor when it has no `SigIgn` line or one that is
/// not a hex mask, in which case SIGHUP keeps its inherited behaviour.
fn hangup_is_wanted(status: &str) -> bool {
    let mask = status
        .lines()
        .find_map(|line| line.strip_prefix("SigIgn:"))
        .and_then(|mask| u64::from_str_radix(mask.trim(), 16).ok());
    mask.is_some_and(|mask| mask & SIGHUP_BIT == 0)
}

/// Forwards every signal of `listeners` to the watchdog, which tells `stop` and ends the process
/// in time; returns when the watchdog does.
async fn enforce(listeners: Vec<(StopSignal, Signal)>, stop: oneshot::Sender<StopSignal>) {
    let (signal_tx, signal_rx) = mpsc::unbounded_channel();
    for (kind, listener) in listeners {
        tokio::spawn(forward(kind, listener, signal_tx.clone()));
    }
    let watchdog = Watchdog {
        deadline: DEADLINE,
        grace: GRACE,
        notify: move |signal| {
            let _ = stop.send(signal);
        },
        force: end_process,
    };
    watchdog.run(signal_rx).await;
}

/// Sends `kind` to `signals` each time `listener` fires, until nobody listens.
async fn forward(
    kind: StopSignal,
    mut listener: Signal,
    signals: mpsc::UnboundedSender<StopSignal>,
) {
    while listener.recv().await.is_some() {
        if signals.send(kind).is_err() {
            break;
        }
    }
}

/// Ends the process at once with SIGKILL: no core dump, which `abort` would write, and a status
/// a service unit can tell from a failure (`RestartPreventExitStatus=SIGKILL`). Falls back to
/// `abort` when the signal cannot be sent.
fn end_process() {
    let sent =
        rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::KILL);
    if sent.is_err() {
        std::process::abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    const SHORT: Duration = Duration::from_millis(400);
    const BRIEF: Duration = Duration::from_millis(150);
    const TICK: Duration = Duration::from_millis(20);
    /// A bit more than the grace period.
    const PAST_GRACE: Duration = Duration::from_millis(170);
    /// What the deadline test allows beyond it before calling the force late.
    const LATE: Duration = Duration::from_millis(700);
    /// A little before the deadline.
    const BEFORE_DEADLINE: Duration = Duration::from_millis(380);
    const SHORT_TWICE: Duration = Duration::from_millis(800);
    const SHORT_THRICE: Duration = Duration::from_millis(1200);

    /// What a watchdog did: the signal it was notified of and when it forced the end.
    #[derive(Default)]
    struct Record {
        notified: Option<StopSignal>,
        forced_after: Option<Duration>,
    }

    /// Runs a watchdog fed by `feed`, which gets the sender, for `window`; returns what it did.
    fn drive<Feed, Fut>(feed: Feed, window: Duration) -> Record
    where
        Feed: FnOnce(mpsc::UnboundedSender<StopSignal>) -> Fut,
        Fut: Future<Output = ()>,
    {
        let record = Arc::new(Mutex::new(Record::default()));
        let (signal_tx, signal_rx) = mpsc::unbounded_channel();
        let started = Instant::now();
        let watchdog = Watchdog {
            deadline: SHORT,
            grace: BRIEF,
            notify: {
                let record = record.clone();
                move |signal| record.lock().unwrap().notified = Some(signal)
            },
            force: {
                let record = record.clone();
                move || record.lock().unwrap().forced_after = Some(started.elapsed())
            },
        };
        cranky_test_utils::block_on(async {
            let both = futures_util::future::join(watchdog.run(signal_rx), feed(signal_tx));
            let _ = tokio::time::timeout(window, both).await;
        });
        Arc::try_unwrap(record).ok().unwrap().into_inner().unwrap()
    }

    /// Sends `signals`, each after its delay, and keeps the sender open.
    async fn send_after(
        sender: mpsc::UnboundedSender<StopSignal>,
        signals: Vec<(Duration, StopSignal)>,
    ) {
        for (delay, signal) in signals {
            tokio::time::sleep(delay).await;
            sender.send(signal).unwrap();
        }
        tokio::time::sleep(SHORT_TWICE).await;
    }

    #[test]
    fn test_nothing_is_forced_before_a_first_signal() {
        let record = drive(|sender| send_after(sender, vec![]), SHORT_TWICE);

        assert!(record.notified.is_none());
        assert!(record.forced_after.is_none());
    }

    #[test]
    fn test_a_single_signal_forces_the_end_at_the_deadline_and_is_notified() {
        let record = drive(
            |sender| send_after(sender, vec![(TICK, StopSignal::Interrupt)]),
            SHORT_THRICE,
        );

        assert_eq!(record.notified, Some(StopSignal::Interrupt));
        let forced = record.forced_after.unwrap();
        assert!(forced >= SHORT, "forced early: {forced:?}");
        assert!(forced < LATE, "forced late: {forced:?}");
    }

    #[test]
    fn test_a_signal_inside_the_grace_period_forces_nothing_early() {
        let record = drive(
            |sender| {
                send_after(
                    sender,
                    vec![(TICK, StopSignal::Term), (TICK, StopSignal::Term)],
                )
            },
            SHORT_THRICE,
        );

        let forced = record.forced_after.unwrap();
        assert!(forced >= SHORT, "forced early: {forced:?}");
    }

    #[test]
    fn test_a_signal_after_the_grace_period_forces_before_the_deadline() {
        let record = drive(
            |sender| {
                send_after(
                    sender,
                    vec![(TICK, StopSignal::HangUp), (PAST_GRACE, StopSignal::Term)],
                )
            },
            SHORT_THRICE,
        );

        assert_eq!(record.notified, Some(StopSignal::HangUp));
        let forced = record.forced_after.unwrap();
        assert!(
            forced < BEFORE_DEADLINE,
            "the second signal did nothing: {forced:?}"
        );
    }

    #[test]
    fn test_a_closed_channel_before_a_signal_forces_nothing() {
        let record = drive(|sender| async move { drop(sender) }, SHORT_TWICE);

        assert!(record.notified.is_none());
        assert!(record.forced_after.is_none());
    }

    #[test]
    fn test_a_channel_closed_after_the_first_signal_still_forces_at_the_deadline() {
        let record = drive(
            |sender| async move {
                sender.send(StopSignal::Term).unwrap();
            },
            SHORT_THRICE,
        );

        assert!(record.forced_after.unwrap() >= SHORT);
    }

    #[test]
    fn test_sighup_is_wanted_when_its_bit_is_clear() {
        assert!(hangup_is_wanted(
            "Name:\tcranky\nSigIgn:\t0000000000001000\n"
        ));
    }

    #[test]
    fn test_sighup_is_not_wanted_when_it_was_inherited_ignored() {
        assert!(!hangup_is_wanted("SigIgn:\t0000000000001001\n"));
    }

    #[test]
    fn test_sighup_is_not_wanted_without_a_mask_or_with_a_garbled_one() {
        assert!(!hangup_is_wanted("Name:\tcranky\n"));
        assert!(!hangup_is_wanted("SigIgn:\tnot-hex\n"));
        assert!(!hangup_is_wanted(""));
    }

    #[test]
    fn test_signals_are_named_for_the_log() {
        assert_eq!(StopSignal::Term.name(), "SIGTERM");
        assert_eq!(StopSignal::Interrupt.name(), "SIGINT");
        assert_eq!(StopSignal::HangUp.name(), "SIGHUP");
    }
}
