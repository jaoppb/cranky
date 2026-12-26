//! How far a click got inside the app, read from its debug log.

use crate::support::{Failure, Outcome, ensure};
use std::process::ExitStatus;

/// The stages of a click, in order: what a log line of each holds, and what it means.
const STAGES: [(&[&str], &str); 4] = [
    (&["wl_pointer Enter"], "the pointer entered a surface"),
    (&["wl_pointer Button"], "the app got the button"),
    (
        &["Received pointer event in module actor", "Click {"],
        "the module got the click",
    ),
    (
        &["Executing shell command"],
        "the app ran the click's command",
    ),
];

/// The meaning of the last stage `log` shows, if it shows any.
fn furthest(log: &str) -> Option<&'static str> {
    let shows = |needles: &[&str]| {
        log.lines()
            .any(|line| needles.iter().all(|needle| line.contains(needle)))
    };
    STAGES
        .iter()
        .rev()
        .find(|(needles, _)| shows(needles))
        .map(|(_, meaning)| *meaning)
}

/// `failure`, followed by how far the click got and the whole `log`.
pub(super) fn explain(failure: &Failure, log: &str) -> Failure {
    let reached = furthest(log).unwrap_or("nothing: no pointer entered the app");
    Failure::new(format!(
        "{failure}\nthe click got this far: {reached}\n{log}"
    ))
}

/// Fails unless the app ended with success and its `log` shows the last stage of a click.
pub(super) fn ensure_complete(status: ExitStatus, log: &str) -> Outcome {
    let last = STAGES.last().map(|(_, meaning)| *meaning);
    ensure(
        || status.success() && furthest(log) == last,
        || {
            format!(
                "cranky ended with {status}, the log showing {:?}\n{log}",
                furthest(log)
            )
        },
    )
}
