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
}

impl Report {
    /// A report of `problems`.
    pub(super) const fn new(problems: Vec<Problem>) -> Self {
        Self { problems }
    }

    /// How many problems were found.
    pub(in crate::app) const fn problem_count(&self) -> usize {
        self.problems.len()
    }

    /// Whether the setup is valid.
    pub(in crate::app) const fn is_valid(&self) -> bool {
        self.problems.is_empty()
    }

    /// The report as `format` says: one line per problem, or `ok`; or the JSON document
    /// `{"ok": bool, "problems": [{kind, subject, path, message}]}`.
    pub(in crate::app) fn render(&self, format: Format) -> String {
        match format {
            Format::Json => {
                let problems: Vec<Value> = self.problems.iter().map(Problem::json).collect();
                format!(
                    "{}\n",
                    json!({ "ok": self.is_valid(), "problems": problems })
                )
            }
            Format::Text if self.is_valid() => "ok\n".to_owned(),
            Format::Text => self.problems.iter().map(Problem::line).collect(),
        }
    }
}
