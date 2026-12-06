//! Pixel assertions and helpers shared by the unit tests.

/// Asserts that the pixel at (`x`, `y`) of a pixmap matches `expected_color` within 0.01 per
/// channel.
#[cfg(test)]
#[macro_export]
macro_rules! assert_pixel_color {
    ($pixmap:expr, $x:expr, $y:expr, $expected_color:expr) => {
        let (red, green, blue, alpha) = $crate::test_utils::get_pixel_color(&mut $pixmap, $x, $y);
        let expected = $expected_color;
        let actual = tiny_skia::Color::from_rgba8(red, green, blue, alpha);

        let diff_r = (actual.red() - expected.red()).abs();
        let diff_g = (actual.green() - expected.green()).abs();
        let diff_b = (actual.blue() - expected.blue()).abs();
        let diff_a = (actual.alpha() - expected.alpha()).abs();

        let tolerance = 0.01;
        if diff_r > tolerance || diff_g > tolerance || diff_b > tolerance || diff_a > tolerance {
            panic!(
                "Pixel at ({}, {}) color mismatch.\nActual: {actual:?}\nExpected: {expected:?}",
                $x, $y
            );
        }
    };
}

/// Asserts that at least one pixel of a pixmap matches `expected_color` within 0.01 per channel.
#[cfg(test)]
#[macro_export]
macro_rules! assert_pixmap_has_color {
    ($pixmap:expr, $expected_color:expr) => {
        let mut found = false;
        let expected = $expected_color;
        let data = $pixmap.data_mut();
        for chunk in data.chunks_exact(4) {
            if let &[red, green, blue, alpha] = chunk {
                let actual = tiny_skia::Color::from_rgba8(red, green, blue, alpha);
                let diff_r = (actual.red() - expected.red()).abs();
                let diff_g = (actual.green() - expected.green()).abs();
                let diff_b = (actual.blue() - expected.blue()).abs();
                let diff_a = (actual.alpha() - expected.alpha()).abs();
                let tolerance = 0.01;
                if diff_r <= tolerance
                    && diff_g <= tolerance
                    && diff_b <= tolerance
                    && diff_a <= tolerance
                {
                    found = true;
                    break;
                }
            }
        }
        if !found {
            panic!("Color {expected:?} not found in pixmap");
        }
    };
}

/// Runs an async test body to completion on a single-threaded tokio runtime
/// with every driver enabled, which is what `#[tokio::test]` set up.
///
/// # Panics
///
/// Panics if the runtime cannot be built.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime must build")
        .block_on(future)
}

/// A throwaway `HOME` (and XDG dirs) for tests that write under it.
///
/// A user override written into `~/.config/cranky/modules`, for example, lands there. Unique
/// per process and per call, so parallel tests — and other checkouts running their own
/// suites — never share files, and the user's real `HOME` is never touched. Removed on drop.
#[cfg(test)]
pub(crate) struct TestHome {
    dir: std::path::PathBuf,
    env: std::sync::Arc<crate::shared::env::domain::AppEnvironment>,
}

#[cfg(test)]
impl TestHome {
    /// # Panics
    ///
    /// Panics if the temporary directory can't be created.
    #[must_use]
    pub(crate) fn new(label: &str) -> Self {
        Self::with_config_dir(label, ".config/cranky")
    }

    /// Like [`Self::new`], but the cranky config directory is `config` under the home, as if
    /// `XDG_CONFIG_HOME` pointed elsewhere.
    ///
    /// # Panics
    ///
    /// Panics if the temporary directory can't be created.
    #[must_use]
    pub(crate) fn with_config_dir(label: &str, config: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "cranky-test-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("failed to create test HOME");

        let env = std::sync::Arc::new(build_env(&dir, &dir.join(config)));
        Self { dir, env }
    }

    /// A new environment with the same directories, for a test that changes it with the
    /// `with_*` methods, which take it by value.
    #[must_use]
    pub(crate) fn fresh_env(&self) -> crate::shared::env::domain::AppEnvironment {
        build_env(&self.dir, self.env.config_dir().as_path())
    }

    /// The directory [`Self::assets_env`] reads builtins from, `assets` under the home; it is not
    /// created.
    #[must_use]
    pub(crate) fn assets_path(&self) -> std::path::PathBuf {
        self.dir.join("assets")
    }

    /// An environment with the same directories that also reads builtins from
    /// [`Self::assets_path`], as `--assets-dir` does.
    #[must_use]
    pub(crate) fn assets_env(&self) -> std::sync::Arc<crate::shared::env::domain::AppEnvironment> {
        std::sync::Arc::new(self.fresh_env().with_assets_dir(
            crate::shared::env::domain::AssetsDir::new(self.assets_path()),
        ))
    }

    /// The home directory itself.
    #[must_use]
    pub(crate) fn path(&self) -> &std::path::Path {
        &self.dir
    }

    /// Whether nothing at all has been created under the home directory.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        std::fs::read_dir(&self.dir).is_ok_and(|mut entries| entries.next().is_none())
    }

    #[must_use]
    pub(crate) fn env(&self) -> std::sync::Arc<crate::shared::env::domain::AppEnvironment> {
        self.env.clone()
    }
}

/// An environment rooted at the test `home`, with the cranky config directory at `config`.
#[cfg(test)]
fn build_env(
    home: &std::path::Path,
    config: &std::path::Path,
) -> crate::shared::env::domain::AppEnvironment {
    crate::shared::env::domain::AppEnvironment::new(
        crate::shared::env::domain::BaseDirectories::new(crate::shared::env::domain::XdgDirs::new(
            crate::shared::env::domain::XdgCacheHome::new(home.join("cache")),
            crate::shared::env::domain::CrankyConfigDir::new(config.to_path_buf()),
            crate::shared::env::domain::XdgRuntimeDir::new(home.join("runtime")),
        )),
        crate::shared::env::domain::RustLog::new(String::new()),
        None,
    )
}

#[cfg(test)]
impl std::ops::Deref for TestHome {
    type Target = crate::shared::env::domain::AppEnvironment;

    fn deref(&self) -> &Self::Target {
        &self.env
    }
}

#[cfg(test)]
impl Drop for TestHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
/// Extracts RGBA pixel color at `(x, y)` from a pixmap.
///
/// # Panics
///
/// Panics if pixel coordinates are out of bounds.
#[must_use]
pub(crate) fn get_pixel_color(
    pixmap: &mut tiny_skia::PixmapMut<'_>,
    x: u32,
    y: u32,
) -> (u8, u8, u8, u8) {
    let width = pixmap.width();
    let height = pixmap.height();
    assert!(
        x < width && y < height,
        "Pixel coordinates ({x}, {y}) out of bounds"
    );
    let data = pixmap.data_mut();
    let y_idx = usize::try_from(y).unwrap_or_default();
    let width_idx = usize::try_from(width).unwrap_or_default();
    let x_idx = usize::try_from(x).unwrap_or_default();
    let idx = y_idx
        .saturating_mul(width_idx)
        .saturating_add(x_idx)
        .saturating_mul(4);
    (
        data[idx],
        data[idx.saturating_add(1)],
        data[idx.saturating_add(2)],
        data[idx.saturating_add(3)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::*;

    #[test]
    fn test_get_pixel_color() {
        let mut pixmap_data = vec![0; 400];
        let mut pixmap = PixmapMut::from_bytes(&mut pixmap_data, 10, 10).unwrap();
        pixmap.fill(Color::from_rgba8(255, 128, 64, 255));

        let (red, green, blue, alpha) = get_pixel_color(&mut pixmap, 5, 5);
        assert_eq!(red, 255);
        assert_eq!(green, 128);
        assert_eq!(blue, 64);
        assert_eq!(alpha, 255);
    }

    #[test]
    #[should_panic(expected = "out of bounds")]
    fn test_get_pixel_color_bounds() {
        let mut pixmap_data = vec![0; 400];
        let mut pixmap = PixmapMut::from_bytes(&mut pixmap_data, 10, 10).unwrap();
        let _ = get_pixel_color(&mut pixmap, 10, 10);
    }

    #[test]
    fn test_assert_macros() {
        let mut pixmap_data = vec![0; 400];
        let mut pixmap = PixmapMut::from_bytes(&mut pixmap_data, 10, 10).unwrap();
        let color = Color::from_rgba8(100, 200, 50, 255);
        pixmap.fill(color);

        assert_pixel_color!(pixmap, 0, 0, color);
        assert_pixmap_has_color!(pixmap, color);
    }
}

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
pub(crate) fn capture_logs(action: impl FnOnce()) -> String {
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
