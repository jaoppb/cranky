//! A throwaway home directory and environment for tests that write under it.

/// A throwaway `HOME` (and XDG dirs) for tests that write under it.
///
/// A user override written into `~/.config/cranky/modules`, for example, lands there. Unique
/// per process and per call, so parallel tests — and other checkouts running their own
/// suites — never share files, and the user's real `HOME` is never touched. Removed on drop.
#[derive(Debug)]
pub struct TestHome {
    dir: std::path::PathBuf,
    env: std::sync::Arc<cranky_env::domain::AppEnvironment>,
}

impl TestHome {
    /// # Panics
    ///
    /// Panics if the temporary directory can't be created.
    #[must_use]
    pub fn new(label: &str) -> Self {
        Self::with_config_dir(label, ".config/cranky")
    }

    /// Like [`Self::new`], but the cranky config directory is `config` under the home, as if
    /// `XDG_CONFIG_HOME` pointed elsewhere.
    ///
    /// # Panics
    ///
    /// Panics if the temporary directory can't be created.
    #[must_use]
    pub fn with_config_dir(label: &str, config: &str) -> Self {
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
    pub fn fresh_env(&self) -> cranky_env::domain::AppEnvironment {
        build_env(&self.dir, self.env.config_dir().as_path())
    }

    /// The directory [`Self::assets_env`] reads builtins from, `assets` under the home; it is not
    /// created.
    #[must_use]
    pub fn assets_path(&self) -> std::path::PathBuf {
        self.dir.join("assets")
    }

    /// An environment with the same directories that also reads builtins from
    /// [`Self::assets_path`], as `--assets-dir` does.
    #[must_use]
    pub fn assets_env(&self) -> std::sync::Arc<cranky_env::domain::AppEnvironment> {
        std::sync::Arc::new(
            self.fresh_env()
                .with_assets_dir(cranky_env::domain::AssetsDir::new(self.assets_path())),
        )
    }

    /// The home directory itself.
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.dir
    }

    /// Whether nothing at all has been created under the home directory.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        std::fs::read_dir(&self.dir).is_ok_and(|mut entries| entries.next().is_none())
    }

    /// The environment rooted at the throwaway home, shared with every clone of the handle.
    #[must_use]
    pub fn env(&self) -> std::sync::Arc<cranky_env::domain::AppEnvironment> {
        self.env.clone()
    }
}

/// An environment rooted at the test `home`, with the cranky config directory at `config`.
fn build_env(
    home: &std::path::Path,
    config: &std::path::Path,
) -> cranky_env::domain::AppEnvironment {
    cranky_env::domain::AppEnvironment::new(
        cranky_env::domain::BaseDirectories::new(cranky_env::domain::XdgDirs::new(
            cranky_env::domain::XdgCacheHome::new(home.join("cache")),
            cranky_env::domain::CrankyConfigDir::new(config.to_path_buf()),
            cranky_env::domain::XdgRuntimeDir::new(home.join("runtime")),
        )),
        cranky_env::domain::RustLog::new(String::new()),
        None,
    )
}

impl std::ops::Deref for TestHome {
    type Target = cranky_env::domain::AppEnvironment;

    fn deref(&self) -> &Self::Target {
        &self.env
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
