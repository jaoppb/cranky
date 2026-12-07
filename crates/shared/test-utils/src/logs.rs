//! Capturing the `tracing` events a piece of code logs.

/// Runs `action` with every `tracing` event it logs on this thread, at any level, written
/// without time or colour to the returned text, one line each as
/// `LEVEL target: message field=value`.
///
/// One process-wide subscriber is installed on first use and kept: a scoped
/// `tracing::subscriber::with_default` races, because a callsite first hit by a thread with
/// no subscriber while exactly one scoped dispatcher is live caches `Interest::never` for
/// every thread, and a concurrent capture then loses that line. The subscriber enables an
/// event only on a thread that is capturing, decided per event (a dynamic filter, so every
/// callsite's interest stays "sometimes" and none is cached as never or always): the other
/// threads still see logging disabled, which `BinaryData`'s `Debug` relies on.
///
/// # Panics
///
/// Panics if another global tracing subscriber is already installed, or if the captured text is
/// not valid UTF-8.
pub fn capture_logs(action: impl FnOnce()) -> String {
    GLOBAL_LOG_SUBSCRIBER.get_or_init(|| {
        use tracing_subscriber::layer::SubscriberExt;
        let capturing =
            tracing_subscriber::filter::dynamic_filter_fn(|_, _| this_thread_captures());
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .without_time()
            .with_ansi(false)
            .with_writer(|| ThreadCapture)
            .finish()
            .with(capturing);
        tracing::subscriber::set_global_default(subscriber).unwrap();
    });
    CAPTURED_LOGS.with_borrow_mut(|captured| *captured = Some(Vec::new()));
    // A thread that registered a callsite before the global was installed may store `never`
    // for it after any rebuild that ran during the install; rebuilding on every capture,
    // after the global is stored, repairs such a stale `never` before this action logs.
    tracing::callsite::rebuild_interest_cache();
    action();
    let bytes = CAPTURED_LOGS.with_borrow_mut(Option::take).unwrap();
    String::from_utf8(bytes).unwrap()
}

/// Whether the current thread is running `capture_logs`.
fn this_thread_captures() -> bool {
    CAPTURED_LOGS.with_borrow(Option::is_some)
}

/// Set once the process-wide subscriber `capture_logs` relies on is installed.
static GLOBAL_LOG_SUBSCRIBER: std::sync::OnceLock<()> = std::sync::OnceLock::new();

thread_local! {
    /// The text this thread's events go to while it runs `capture_logs`, `None` otherwise.
    static CAPTURED_LOGS: std::cell::RefCell<Option<Vec<u8>>> =
        const { std::cell::RefCell::new(None) };
}

/// Appends what the subscriber writes to the current thread's capture (the filter lets
/// nothing through on a thread that is not capturing).
struct ThreadCapture;

impl std::io::Write for ThreadCapture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        CAPTURED_LOGS.with_borrow_mut(|captured| append_to_capture(captured, bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Appends `bytes` to a thread's `captured` text, if that thread is capturing.
fn append_to_capture(captured: &mut Option<Vec<u8>>, bytes: &[u8]) {
    if let Some(buffer) = captured {
        buffer.extend_from_slice(bytes);
    }
}
