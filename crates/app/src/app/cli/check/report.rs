//! What `config check` found, and how it prints it.

use crate::app::cli::inspect::Format;
use serde_json::{Value, json};
use std::path::PathBuf;

/// What a problem is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// The configuration file.
    Config,
    /// A module script.
    Module,
    /// A style sheet.
    Style,
}

impl Kind {
    /// The word text and JSON output use for the kind.
    const fn word(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::Module => "module",
            Self::Style => "style",
        }
    }
}

/// One thing wrong with the setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Problem {
    kind: Kind,
    subject: String,
    path: Option<PathBuf>,
    message: String,
}

impl Problem {
    /// A problem of `kind` with `subject`, the file, module or sheet it is about, and `message`.
    pub(super) fn new(kind: Kind, subject: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind,
            subject: subject.into(),
            path: None,
            message: message.into(),
        }
    }

    /// The file the problem was found in, when there is one.
    pub(super) fn in_file(mut self, path: Option<PathBuf>) -> Self {
        self.path = path;
        self
    }

    fn json(&self) -> Value {
        json!({
            "kind": self.kind.word(),
            "subject": self.subject,
            "path": self.path,
            "message": self.message,
        })
    }

    fn line(&self) -> String {
        let place = self
            .path
            .as_ref()
            .map_or_else(String::new, |path| format!(" ({})", path.display()));
        format!(
            "{} {}: {}{place}\n",
            self.kind.word(),
            self.subject,
            self.message
        )
    }
}

/// Every problem `config check` found; empty for a valid setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct Report {
    problems: Vec<Problem>,
    outputs: Option<Vec<String>>,
    note: Option<String>,
}

impl Report {
    /// A report of `problems`.
    pub(super) const fn new(problems: Vec<Problem>) -> Self {
        Self {
            problems,
            outputs: None,
            note: None,
        }
    }

    /// This report of a check that read the connected `outputs`; `None` when it did not.
    pub(super) fn with_outputs(mut self, outputs: Option<Vec<String>>) -> Self {
        self.outputs = outputs;
        self
    }

    /// This report with `note`, a line about what was checked that is not a problem.
    pub(super) fn with_note(mut self, note: Option<String>) -> Self {
        self.note = note;
        self
    }

    /// How many problems were found.
    pub(in crate::app) const fn problem_count(&self) -> usize {
        self.problems.len()
    }

    /// Whether the setup is valid.
    pub(in crate::app) const fn is_valid(&self) -> bool {
        self.problems.is_empty()
    }

    /// The report as `format` says: one line per problem, or `ok`, then the note if there is
    /// one; or the JSON document
    /// `{"ok": bool, "outputs": [name] | null, "problems": [{kind, subject, path, message}]}`.
    pub(in crate::app) fn render(&self, format: Format) -> String {
        match format {
            Format::Json => self.json(),
            Format::Text => self.text(),
        }
    }

    fn json(&self) -> String {
        let problems: Vec<Value> = self.problems.iter().map(Problem::json).collect();
        let document =
            json!({ "ok": self.is_valid(), "outputs": self.outputs, "problems": problems });
        format!("{document}\n")
    }

    fn text(&self) -> String {
        let mut text: String = if self.is_valid() {
            "ok\n".to_owned()
        } else {
            self.problems.iter().map(Problem::line).collect()
        };
        if let Some(note) = &self.note {
            text.extend(["note: ", note.as_str(), "\n"]);
        }
        text
    }
}
