//! The panic hook that writes the report, and the one process-wide list it leaves entries in.
//!
//! Rust aborts the process when a panic happens inside a panic hook, so nothing here panics, waits
//! on a lock or calls `tracing`: it uses `std` only and every fallible step returns instead.

use super::list::{CrashEntry, CrashList, CrashOutcome, LIMIT_REACHED};
use super::report::{CrashReport, ReportName, write_crash_report};
use crate::app::cli::{Reader, line};
use cranky_config::domain::{Remarks, Wording};
use cranky_module_runtime::domain::{CurrentModule, current_module};
use std::io::Write as _;
use std::panic::PanicHookInfo;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// The state directory the hook writes into, set once; `None` inside when it could not be made.
static DIRECTORY: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Whether the configuration turned remarks off, which the hook reads without a lock.
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// The remark that may follow the path of a written report.
const WRITTEN: [&str; 1] = ["I kept notes."];
/// The remark that may follow why no report was written.
const NOT_WRITTEN: [&str; 1] = ["not even notes."];

/// What the hook did, for the run of this process.
static LIST: CrashList = CrashList::new();

/// The label of a panic outside any module, and the text of a missing location.
const UNKNOWN: &str = "unknown";

/// Sets the panic hook that writes a crash report into `directory`, once per process: a later
/// call does nothing. With no directory the hook writes nothing and says why.
///
/// The previous hook runs first, so what the default hook prints is unchanged.
pub fn install_crash_hook(directory: Option<PathBuf>) {
    if DIRECTORY.set(directory).is_err() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        report_panic(info);
    }));
}

/// Has the hook's lines carry their remarks or not, as the configuration says now.
pub(in crate::app) fn follow_wording(remarks: Remarks) {
    HIDDEN.store(remarks == Remarks::Hidden, Ordering::Relaxed);
}

/// The panics the hook handled, oldest first, that nobody has taken yet.
#[must_use]
pub fn crash_entries() -> Vec<CrashEntry> {
    LIST.entries()
}

/// The list the hook records into, for the app that reads it.
pub(in crate::app) const fn process_crash_list() -> &'static CrashList {
    &LIST
}

/// Writes the report of the panic `info`, says what became of it on stderr and lists it.
fn report_panic(info: &PanicHookInfo<'_>) {
    let Some(number) = LIST.admit() else {
        say(&CrashOutcome::NotWritten(LIMIT_REACHED.to_owned()));
        return;
    };
    let current = current_module();
    let label = current
        .as_ref()
        .map_or_else(|| UNKNOWN.to_owned(), label_of);
    let outcome = attempt(info, &label, number);
    say(&outcome);
    LIST.record(CrashEntry::new(
        current.map(|module| module.id()),
        label,
        outcome,
    ));
}

/// The module as the report names it: its key, or its id alone when it has none.
fn label_of(module: &CurrentModule) -> String {
    module
        .key()
        .map_or_else(|| module.id().value().to_string(), ToString::to_string)
}

/// Writes the report of the `number`th panic into the state directory.
fn attempt(info: &PanicHookInfo<'_>, label: &str, number: usize) -> CrashOutcome {
    let Some(Some(directory)) = DIRECTORY.get() else {
        return CrashOutcome::NotWritten("state directory unavailable".to_owned());
    };
    let counter = u32::try_from(number).unwrap_or(u32::MAX);
    let name = ReportName::new(unix_seconds(), std::process::id(), counter);
    let report = CrashReport::new(label.to_owned(), location_of(info), message_of(info));
    match write_crash_report(directory, name, &report) {
        Ok(path) => CrashOutcome::Written(path),
        Err(error) => CrashOutcome::NotWritten(format!("write failed: {}", error.kind())),
    }
}

/// The seconds since the Unix epoch, 0 when the clock is before it.
fn unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// `file:line:column` of the panic, or `unknown` when it carries none.
fn location_of(info: &PanicHookInfo<'_>) -> String {
    info.location()
        .map_or_else(|| UNKNOWN.to_owned(), ToString::to_string)
}

/// The text of the panic, the same words the module watcher uses when there is none.
fn message_of(info: &PanicHookInfo<'_>) -> String {
    info.payload_as_str()
        .unwrap_or("the panic carried no text")
        .to_owned()
}

/// Prints what this hook adds to stderr, ignoring a failed write.
fn say(outcome: &CrashOutcome) {
    let remarks = if HIDDEN.load(Ordering::Relaxed) {
        Remarks::Hidden
    } else {
        Remarks::Shown
    };
    let wording = Wording::default().with_remarks(remarks);
    let text = said(outcome, wording, Reader::of_stderr(None));
    let _ = std::io::stderr().write_all(text.as_bytes());
}

/// What became of the report, as `reader` gets it under `wording`.
fn said(outcome: &CrashOutcome, wording: Wording, reader: Reader) -> String {
    let (fact, remarks) = match outcome {
        CrashOutcome::Written(path) => (
            format!("cranky: crash report written to {}\n", path.display()),
            WRITTEN,
        ),
        CrashOutcome::NotWritten(reason) => (
            format!("cranky: no crash report written: {reason}\n"),
            NOT_WRITTEN,
        ),
    };
    fact + line(wording, reader, &remarks).as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_gets_the_remark_of_the_outcome_and_a_program_only_the_fact() {
        let written = CrashOutcome::Written(PathBuf::from("/tmp/crash-1.txt"));
        let failed = CrashOutcome::NotWritten("limit of 5 reached".to_owned());
        let wording = Wording::default();
        assert_eq!(
            said(&written, wording, Reader::Person),
            "cranky: crash report written to /tmp/crash-1.txt\nI kept notes.\n"
        );
        assert_eq!(
            said(&failed, wording, Reader::Person),
            "cranky: no crash report written: limit of 5 reached\nnot even notes.\n"
        );
        assert_eq!(
            said(&failed, wording, Reader::Program),
            "cranky: no crash report written: limit of 5 reached\n"
        );
    }
}
