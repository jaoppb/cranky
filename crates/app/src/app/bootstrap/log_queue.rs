//! The queue the log file is written through: it drops a line when full rather than making the
//! bar wait on the disk, and writes into the file how many it lost.

use std::io::{self, Write};
use std::sync::{Arc, OnceLock};
use tracing_appender::non_blocking::{ErrorCounter, NonBlocking, NonBlockingBuilder, WorkerGuard};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime, SystemTime};

/// A non-blocking writer to `writer` that holds `lines` waiting lines and drops what comes while
/// it is full.
///
/// The lost lines are counted in a notice the writing thread puts before its next write, or on
/// its next flush, so the notice never takes a place in the queue and cannot be lost itself.
pub(super) fn counted(
    writer: impl Write + Send + 'static,
    lines: usize,
) -> (NonBlocking, WorkerGuard) {
    let counter = Arc::new(OnceLock::new());
    let (non_blocking, guard) = NonBlockingBuilder::default()
        .buffered_lines_limit(lines)
        .lossy(true)
        .finish(LossNoting::new(writer, Arc::clone(&counter)));
    // The counter exists only once the queue does; no line is lost before the first one is sent.
    let _ = counter.set(non_blocking.error_counter());
    (non_blocking, guard)
}

/// The writer of the worker thread: `inner`, with a notice of the lines `counter` says the queue
/// dropped since the last one.
struct LossNoting<W> {
    inner: W,
    counter: Arc<OnceLock<ErrorCounter>>,
    noted: usize,
}

impl<W: Write> LossNoting<W> {
    const fn new(inner: W, counter: Arc<OnceLock<ErrorCounter>>) -> Self {
        Self {
            inner,
            counter,
            noted: 0,
        }
    }

    /// Writes the notice if lines were lost since the last one; a notice that cannot be written
    /// is tried again at the next write, and does not hold back the line that follows it.
    fn note_lost(&mut self) {
        let dropped = self.counter.get().map_or(0, ErrorCounter::dropped_lines);
        let lost = dropped.saturating_sub(self.noted);
        if lost > 0 && self.inner.write_all(notice(lost).as_bytes()).is_ok() {
            self.noted = dropped;
        }
    }
}

impl<W: Write> Write for LossNoting<W> {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        self.note_lost();
        // The whole line at once, so a notice never lands in the middle of one.
        self.inner.write_all(line)?;
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.note_lost();
        self.inner.flush()
    }
}

/// The line that says `lost` lines are missing from the file, dated like the lines around it.
fn notice(lost: usize) -> String {
    let mut time = String::new();
    let _ = SystemTime.format_time(&mut Writer::new(&mut time));
    format!("{time}  WARN cranky::app::bootstrap: the log queue was full, lines lost: {lost}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, PoisonError, mpsc};
    use std::time::Duration;

    #[derive(Clone, Default)]
    struct Written(Arc<Mutex<Vec<u8>>>);

    impl Written {
        fn text(&self) -> String {
            let bytes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            String::from_utf8(bytes.clone()).unwrap()
        }
    }

    impl Write for Written {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// A disk that stalls: each write tells `entered`, then waits until `release` is dropped.
    struct Stalled {
        entered: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
        written: Written,
    }

    impl Write for Stalled {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let _ = self.entered.send(());
            let _ = self.release.recv();
            self.written.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Sends `count` lines through a queue of `lines` while the disk stalls on the first one,
    /// then lets it go and returns what reached it.
    fn burst(lines: usize, count: usize) -> String {
        let written = Written::default();
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let stalled = Stalled {
            entered: entered_tx,
            release: release_rx,
            written: written.clone(),
        };
        let (mut writer, guard) = counted(stalled, lines);
        writer.write_all(b"line 0\n").unwrap();
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        for index in 1..count {
            writer
                .write_all(format!("line {index}\n").as_bytes())
                .unwrap();
        }
        drop(release);
        drop(guard);
        written.text()
    }

    #[test]
    fn test_a_burst_longer_than_the_queue_has_its_loss_counted_in_the_file() {
        // One line is on the disk and four wait, so five of the ten are dropped.
        let text = burst(4, 10);

        let notices: Vec<&str> = text.lines().filter(|line| line.contains("lost")).collect();
        assert_eq!(notices.len(), 1, "{text}");
        assert!(notices[0].ends_with("lines lost: 5"), "{text}");
        assert!(notices[0].contains(" WARN "), "{text}");
        let kept = text
            .lines()
            .filter(|line| line.starts_with("line "))
            .count();
        assert_eq!(kept, 5, "{text}");
    }

    #[test]
    fn test_a_burst_that_fits_the_queue_loses_nothing_and_says_nothing() {
        let text = burst(4, 5);

        assert_eq!(text, "line 0\nline 1\nline 2\nline 3\nline 4\n");
    }

    /// A counter that says two lines were dropped, with the queue that dropped them.
    fn two_dropped() -> (Arc<OnceLock<ErrorCounter>>, mpsc::Sender<()>, WorkerGuard) {
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let stalled = Stalled {
            entered: entered_tx,
            release: release_rx,
            written: Written::default(),
        };
        let (mut writer, guard) = counted(stalled, 1);
        writer.write_all(b"on the disk\n").unwrap();
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        for _ in 0..3 {
            writer.write_all(b"queued or dropped\n").unwrap();
        }
        let counter = Arc::new(OnceLock::from(writer.error_counter()));
        (counter, release, guard)
    }

    #[test]
    fn test_a_flush_notes_a_loss_once() {
        let (counter, release, guard) = two_dropped();
        let written = Written::default();
        let mut noting = LossNoting::new(written.clone(), counter);

        noting.flush().unwrap();
        noting.flush().unwrap();

        let text = written.text();
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(text.ends_with("lines lost: 2\n"), "{text}");
        drop(release);
        drop(guard);
    }

    /// A file whose first write fails.
    struct FailsOnce {
        failed: Option<()>,
        written: Written,
    }

    impl Write for FailsOnce {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.failed.replace(()).map_or_else(
                || Err(io::Error::other("disk full")),
                |()| self.written.write(bytes),
            )
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn test_a_notice_that_fails_is_tried_again_and_the_line_is_still_written() {
        let (counter, release, guard) = two_dropped();
        let written = Written::default();
        let file = FailsOnce {
            failed: None,
            written: written.clone(),
        };
        let mut noting = LossNoting::new(file, counter);

        noting.write_all(b"next\n").unwrap();
        noting.flush().unwrap();

        let text = written.text();
        assert!(text.starts_with("next\n"), "{text}");
        assert!(text.ends_with("lines lost: 2\n"), "{text}");
        drop(release);
        drop(guard);
    }
}
