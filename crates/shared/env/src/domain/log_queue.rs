//! The size of the queue the log file is written through, from `$CRANKY_LOG_QUEUE`.

/// The lines the queue holds when the variable does not say otherwise.
const DEFAULT_LINES: usize = 1024;

/// The most lines the variable may ask for; the queue is allocated in full at start.
const MAX_LINES: usize = 128_000;

/// How many lines of the log may wait for the file, and the value of `$CRANKY_LOG_QUEUE` that
/// was refused, if one was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogQueue {
    lines: usize,
    rejected: Option<String>,
}

impl LogQueue {
    /// The queue of an environment that says nothing: 1024 lines.
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            lines: DEFAULT_LINES,
            rejected: None,
        }
    }

    /// Resolves the queue from the value of the variable (`None` when unset): a number from 1 to
    /// 128000 is taken, an empty value counts as unset, and anything else keeps 1024 lines and is
    /// remembered as [`rejected`](Self::rejected).
    #[must_use]
    pub fn resolve(value: Option<&str>) -> Self {
        let Some(value) = value.filter(|value| !value.is_empty()) else {
            return Self::standard();
        };
        match value.parse() {
            Ok(lines @ 1..=MAX_LINES) => Self {
                lines,
                rejected: None,
            },
            _ => Self {
                lines: DEFAULT_LINES,
                rejected: Some(value.to_owned()),
            },
        }
    }

    /// How many lines the queue holds, at least 1.
    #[must_use]
    pub const fn lines(&self) -> usize {
        self.lines
    }

    /// The value that was given and not taken, for the caller to warn about.
    #[must_use]
    pub fn rejected(&self) -> Option<&str> {
        self.rejected.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_an_unset_or_empty_value_gives_1024_lines_without_a_warning() {
        for value in [None, Some("")] {
            let queue = LogQueue::resolve(value);
            assert_eq!((queue.lines(), queue.rejected()), (1024, None), "{value:?}");
        }
    }

    #[test]
    fn test_a_number_from_1_to_128000_is_taken() {
        for (value, lines) in [("1", 1), ("8192", 8192), ("128000", 128_000)] {
            let queue = LogQueue::resolve(Some(value));
            assert_eq!((queue.lines(), queue.rejected()), (lines, None), "{value}");
        }
    }

    #[test]
    fn test_any_other_value_is_rejected_and_keeps_1024_lines() {
        for value in ["0", "128001", "-1", "many", " 64", "1.5"] {
            let queue = LogQueue::resolve(Some(value));
            assert_eq!(
                (queue.lines(), queue.rejected()),
                (1024, Some(value)),
                "{value}"
            );
        }
    }
}
