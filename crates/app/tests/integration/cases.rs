//! The case list and the runner that replaces libtest.

use crate::args::Selection;
use crate::sandbox::{self, Sandbox};
use crate::support::{Context, Failure, Outcome, ensure, say, within_for};
use crate::{audio, battery, brightness, dbus, full, mpris, notifications, systray, wayland};
use futures::future::select_all;
use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};
use tokio::signal::unix::{SignalKind, signal};

/// Deadline of the whole run, on top of the one on every wait.
const RUN: Duration = Duration::from_mins(3);

/// Signals that end the run early: a closed terminal, Ctrl-C, Ctrl-\ and
/// a plain `kill`.
const STOP_SIGNALS: [SignalKind; 4] = [
    SignalKind::hangup(),
    SignalKind::interrupt(),
    SignalKind::quit(),
    SignalKind::terminate(),
];

pub(crate) type CaseFuture = Pin<Box<dyn Future<Output = Outcome>>>;

pub(crate) struct Case {
    name: &'static str,
    run: fn() -> CaseFuture,
}

impl Case {
    pub(crate) const fn new(name: &'static str, run: fn() -> CaseFuture) -> Self {
        Self { name, run }
    }
}

/// Builds a [`Case`] named after the async function that runs it.
macro_rules! case {
    ($module:ident :: $function:ident) => {
        $crate::cases::Case::new(
            concat!(stringify!($module), "::", stringify!($function)),
            || Box::pin($function()),
        )
    };
}
pub(crate) use case;

fn all() -> Vec<Case> {
    let mut cases = dbus::cases();
    cases.extend(audio::cases());
    cases.extend(battery::cases());
    cases.extend(brightness::cases());
    cases.extend(mpris::cases());
    cases.extend(notifications::cases());
    cases.extend(systray::cases());
    cases.extend(wayland::cases());
    cases.extend(full::cases());
    cases
}

fn runtime() -> Outcome<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("build the tokio runtime")
}

/// Parent side: starts the sandbox and runs the selected cases, each in a
/// process of its own, so the tasks and connections a case leaves behind end
/// with it.
pub(crate) fn run_selected(selection: &Selection) -> Outcome {
    let names: Vec<&str> = all()
        .iter()
        .map(|case| case.name)
        .filter(|name| selection.accepts(name))
        .collect();
    if selection.list() {
        for name in &names {
            say(format_args!("{name}: test"));
        }
        return Ok(());
    }
    if names.is_empty() {
        say(format_args!(
            "integration: the arguments select no case, nothing to run"
        ));
        return Ok(());
    }

    runtime()?.block_on(run_until_stopped(&names))
}

/// Runs the cases in the sandbox unless a stop signal comes first.
async fn run_until_stopped(names: &[&str]) -> Outcome {
    let mut signals = STOP_SIGNALS
        .iter()
        .map(|kind| signal(*kind).context("watch for a stop signal"))
        .collect::<Outcome<Vec<_>>>()?;
    let stopped = select_all(signals.iter_mut().map(|signal| Box::pin(signal.recv())));
    // Dropping the run, on a signal as on any error, kills the servers
    // and the running case and removes the runtime directory.
    tokio::select! {
        outcome = run_in_sandbox(names) => outcome,
        _ = stopped => Err(Failure::new("stopped by a signal")),
    }
}

async fn run_in_sandbox(names: &[&str]) -> Outcome {
    let sandbox = Sandbox::start().await?;
    say(format_args!("\nrunning {} integration cases", names.len()));
    let failed = within_for(RUN, "the cases to finish", run_each(&sandbox, names)).await;
    sandbox.stop().await;
    let failed = failed?;
    say(format_args!(""));
    ensure(
        || failed.is_empty(),
        || {
            format!(
                "{} of {} cases failed: {}",
                failed.len(),
                names.len(),
                failed.join(", ")
            )
        },
    )
}

/// Runs and reports each case; returns the names of the ones that failed.
async fn run_each<'a>(sandbox: &Sandbox, names: &[&'a str]) -> Vec<&'a str> {
    let mut failed = Vec::new();
    for name in names {
        let started = Instant::now();
        match sandbox.run_case(name).await {
            Ok(()) => say(format_args!("case {name} ... ok ({:?})", started.elapsed())),
            Err(failure) => {
                say(format_args!("case {name} ... FAILED\n{failure}"));
                failed.push(*name);
            }
        }
    }
    failed
}

/// Child side: runs the case called exactly `name`, inside the sandbox.
pub(crate) fn run_one(name: &str) -> Outcome {
    sandbox::ensure_inside()?;
    let case = all()
        .into_iter()
        .find(|case| case.name == name)
        .ok_or_else(|| Failure::new(format!("no case is called {name}")))?;
    runtime()?.block_on((case.run)())
}
