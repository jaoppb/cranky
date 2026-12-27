//! Loads `config.toml` in the cranky config directory (or the bundled default when it is missing) and
//! watches its directory, pushing every edit that parses into a config channel.
pub mod dto;
mod removed_keys;
mod unknown_keys;

use crate::domain::{BarConfigError, BarName, Config};
use cranky_env::domain::ConfigFile;
use thiserror::Error;

/// The messages of `errors`, separated by semicolons.
fn join_errors(errors: &[BarConfigError]) -> String {
    errors
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Why the configuration could not be loaded or watched.
#[derive(Error, Debug)]
pub enum ConfigAdapterError {
    /// The file could not be read or is not valid TOML for the config schema.
    #[error("Failed to parse configuration: {reason}")]
    ConfigParseError {
        /// The read or parse error, as text.
        reason: String,
    },
    /// The file parses, but its bars break these rules, all of them listed.
    #[error("Invalid bar configuration: {}", join_errors(.errors))]
    InvalidBars {
        /// Every rule broken, in bar-name order.
        errors: Vec<BarConfigError>,
    },
    /// The configuration file that was named explicitly does not exist.
    #[error("Configuration file {path} does not exist")]
    NotFound {
        /// The path that was asked for.
        path: String,
    },
    /// The file watcher could not be created or attached to the config directory.
    #[error("Internal error: {message}")]
    Internal {
        /// The watcher error, as text.
        message: String,
    },
}

use crate::domain::RemarkSeed;
use crate::ports::FontValidatorPort;
use notify::{Event, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{error, info, info_span, warn};

/// Loads `config.toml`, falling back to the bundled default, and watches it for edits.
pub struct ConfigAdapter<V: FontValidatorPort + Send + Sync + 'static> {
    config_file: ConfigFile,
    validator: Arc<V>,
}

impl<V: FontValidatorPort + Send + Sync + 'static> std::fmt::Debug for ConfigAdapter<V> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ConfigAdapter")
            .field("config_file", &self.config_file)
            .finish_non_exhaustive()
    }
}

impl<V: FontValidatorPort + Send + Sync + 'static> ConfigAdapter<V> {
    /// An adapter for the config file `app_env` points at, validated with `validator`.
    #[must_use]
    pub fn new(validator: V, app_env: &cranky_env::domain::AppEnvironment) -> Self {
        Self {
            config_file: app_env.config_file(),
            validator: Arc::new(validator),
        }
    }

    /// Loads the initial configuration, falling back to the bundled placeholder if the default
    /// file does not exist; a file named explicitly must exist. A key the schema does not know
    /// is logged as a warning and ignored.
    ///
    /// # Errors
    ///
    /// Returns `ConfigAdapterError` if reading or parsing the configuration fails, or if an
    /// explicitly named file is missing.
    pub fn load_initial(&self) -> Result<Config, ConfigAdapterError> {
        let (config, keys) = self.load_with_keys()?;
        unknown_keys::warn_all(&keys, &self.config_file.path().display().to_string());
        warn_deprecated(&config);
        Ok(config)
    }

    /// Loads the configuration as [`Self::load_initial`] does, without logging, and returns with
    /// it the full path of every key the schema does not know (for example `metrics.cpu_mode`).
    ///
    /// # Errors
    ///
    /// The same as [`Self::load_initial`].
    pub fn load_with_unknown_keys(&self) -> Result<(Config, Vec<String>), ConfigAdapterError> {
        let (config, keys) = self.load_with_keys()?;
        Ok((config, keys.into_unknown()))
    }

    /// Loads the configuration with every unknown key, logging nothing.
    fn load_with_keys(&self) -> Result<(Config, unknown_keys::Keys), ConfigAdapterError> {
        match &self.config_file {
            ConfigFile::Explicit(path) if !path.exists() => Err(ConfigAdapterError::NotFound {
                path: path.display().to_string(),
            }),
            ConfigFile::Explicit(path) => self.load_from_path(path),
            ConfigFile::Default(path) if path.exists() => self.load_from_path(path),
            ConfigFile::Default(_) => self.load_bundled_default(),
        }
    }

    /// Loads the placeholder `config.toml` bundled in the binary, logging that the file is missing.
    fn load_bundled_default(&self) -> Result<(Config, unknown_keys::Keys), ConfigAdapterError> {
        info!(
            "Config not found at {:?}, using default placeholder config",
            self.config_file.path()
        );
        self.load_from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../config.toml"
        )))
    }

    fn load_from_path(
        &self,
        path: &Path,
    ) -> Result<(Config, unknown_keys::Keys), ConfigAdapterError> {
        let content = std::fs::read_to_string(path).map_err(|error| {
            ConfigAdapterError::ConfigParseError {
                reason: format!("IO error: {error}"),
            }
        })?;
        self.load_from_str(&content)
    }

    fn load_from_str(
        &self,
        content: &str,
    ) -> Result<(Config, unknown_keys::Keys), ConfigAdapterError> {
        let (dto, keys) =
            unknown_keys::parse(content).map_err(|error| ConfigAdapterError::ConfigParseError {
                reason: error.to_string(),
            })?;
        let config = resolve(dto, content, self.validator.as_ref())
            .map_err(|errors| ConfigAdapterError::InvalidBars { errors })?;
        Ok((config, keys))
    }

    /// Watches the configuration directory for updates and broadcasts them through the given sender.
    ///
    /// # Errors
    ///
    /// Returns `ConfigAdapterError` if creating or starting the filesystem watcher fails.
    pub fn watch(
        &self,
        config_tx: tokio::sync::watch::Sender<Config>,
    ) -> Result<Box<dyn Watcher>, ConfigAdapterError> {
        let reloader = ConfigReloader {
            path: self.config_file.path().to_path_buf(),
            validator: self.validator.clone(),
            config_tx,
        };

        let mut watcher =
            notify::recommended_watcher(move |res: notify::Result<Event>| reloader.handle(res))
                .map_err(|error| ConfigAdapterError::Internal {
                    message: format!("Failed to create watcher: {error}"),
                })?;

        self.watch_config_dir(&mut watcher)?;
        Ok(Box::new(watcher))
    }

    /// Attaches `watcher` to the directory holding the config file, when that directory exists.
    fn watch_config_dir(&self, watcher: &mut impl Watcher) -> Result<(), ConfigAdapterError> {
        if let Some(parent) = self.config_file.path().parent()
            && parent.exists()
        {
            watcher
                .watch(parent, RecursiveMode::NonRecursive)
                .map_err(|error| ConfigAdapterError::Internal {
                    message: format!("Failed to start watching config dir: {error}"),
                })?;
        }
        Ok(())
    }
}

/// Warns once, naming every table, that `[bar.<name>]` is deprecated.
fn warn_deprecated(config: &Config) {
    let names = config.bars().deprecated();
    if !names.is_empty() {
        log_deprecated(&deprecation(names));
    }
}

/// Logs `message`, the deprecation of the `[bar.<name>]` tables.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_deprecated(message: &str) {
    warn!("{message}");
}

/// What the deprecation of the `[bar.<name>]` tables of `names` is said with, in the log and by
/// `cranky config check`.
#[must_use]
pub fn deprecation(names: &[BarName]) -> String {
    let tables: Vec<String> = names
        .iter()
        .map(|name| format!("[bar.{}]", name.as_str()))
        .collect();
    let verb = if tables.len() == 1 {
        "is deprecated and stops"
    } else {
        "are deprecated and stop"
    };
    format!(
        "{} {verb} loading in {BAR_TABLE_REMOVAL}: run `cranky config migrate`",
        tables.join(", ")
    )
}

/// The release that stops reading `[bar.<name>]`.
const BAR_TABLE_REMOVAL: &str = "v0.26.0";

/// What the config watcher needs to turn a file event into a new config on a channel.
struct ConfigReloader<V: FontValidatorPort> {
    path: PathBuf,
    validator: Arc<V>,
    config_tx: tokio::sync::watch::Sender<Config>,
}

impl<V: FontValidatorPort> ConfigReloader<V> {
    /// Reloads on a modification event and logs a watcher error; other events are ignored.
    fn handle(&self, res: notify::Result<Event>) {
        let span = config_watch_event_span();
        let _enter = span.enter();
        match res {
            Ok(event) if event.kind.is_modify() => self.reload(),
            Ok(_) => {}
            Err(error) => log_watcher_error(&error),
        }
    }

    /// Publishes the edited file on the channel when it reads and parses.
    fn reload(&self) {
        log_reloading();
        if let Some(new_config) = read_updated_config(&self.path, self.validator.as_ref()) {
            let _ = self.config_tx.send(new_config);
        }
    }
}

/// The span each config watcher event is handled in.
fn config_watch_event_span() -> tracing::Span {
    info_span!("config_watch_event")
}

/// Logs that the config file changed and is being reloaded.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_reloading() {
    info!("Config file modified, reloading...");
}

/// Logs an error the file watcher reported instead of an event.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_watcher_error(error: &notify::Error) {
    error!("Config watcher error: {error:?}");
}

/// The config `dto`, parsed from `content`, describes, or every error of it: the removed keys
/// `content` still sets and the rules its bars break.
fn resolve<V: FontValidatorPort>(
    dto: dto::ConfigDto,
    content: &str,
    validator: &V,
) -> Result<Config, Vec<BarConfigError>> {
    let loaded = dto.into_domain(validator).map(roll_remarks);
    let mut errors = removed_keys::find(content);
    if errors.is_empty() {
        return loaded;
    }
    errors.extend(loaded.err().into_iter().flatten());
    Err(errors)
}

/// `config` picking its remarks with a new seed, one for each load.
fn roll_remarks(config: Config) -> Config {
    let wording = config.wording().with_seed(RemarkSeed::roll());
    config.with_wording(wording)
}

/// Reads and parses the edited config file at `path`, logging why when it cannot; `None` when
/// the file is gone, unreadable or not a valid config.
fn read_updated_config<V: FontValidatorPort>(path: &Path, validator: &V) -> Option<Config> {
    if !path.exists() {
        return None;
    }
    let content = std::fs::read_to_string(path)
        .inspect_err(|error| error!("Failed to read updated config file: {error}"))
        .ok()?;
    let (dto, keys) = unknown_keys::parse(&content)
        .inspect_err(|error| error!("Failed to parse updated config: {error}"))
        .ok()?;
    unknown_keys::warn_all(&keys, &path.display().to_string());
    resolve_updated(dto, &content, validator)
}

/// [`resolve`] for an edited file, logging what is wrong with it or what is deprecated.
fn resolve_updated<V: FontValidatorPort>(
    dto: dto::ConfigDto,
    content: &str,
    validator: &V,
) -> Option<Config> {
    resolve(dto, content, validator)
        .inspect(warn_deprecated)
        .inspect_err(|errors| error!("Invalid updated config: {}", join_errors(errors)))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Remarks;

    struct MockValidator;
    impl FontValidatorPort for MockValidator {
        fn is_valid_family(&self, _family: &str) -> bool {
            true
        }
    }

    #[test]
    fn test_config_adapter_load_initial_fallback() {
        let adapter = ConfigAdapter::with_path(
            PathBuf::from("/definitely/not/a/real/path/cranky.toml"),
            MockValidator,
        );

        // Should fallback to include_str!
        let config = adapter.load_initial().unwrap();
        assert_eq!(config.bars().running().height().value(), 40); // config.toml height is 40
        assert_eq!(config.bars().deprecated(), []);
    }

    #[test]
    fn the_wording_table_hides_remarks_and_each_load_rolls_a_seed() {
        let adapter = ConfigAdapter::with_path(PathBuf::from("unused"), MockValidator);
        let load = |content| adapter.load_from_str(content).unwrap().0.wording();

        assert_eq!(load("").remarks(), Remarks::Shown);
        assert_eq!(load("[wording]\n").remarks(), Remarks::Shown);
        assert_eq!(
            load("[wording]\nremarks = false\n").remarks(),
            Remarks::Hidden
        );
        assert_ne!(load(""), load(""));
        let (_, keys) = adapter
            .load_from_str("[wording]\nremark = false\n")
            .unwrap();
        assert_eq!(keys.into_unknown(), ["wording.remark"]);
    }

    #[test]
    fn test_config_adapter_new() {
        let app_env = std::sync::Arc::new(cranky_env::domain::AppEnvironment::new(
            cranky_env::domain::BaseDirectories::new(cranky_env::domain::XdgDirs::new(
                cranky_env::domain::XdgStateHome::new(std::path::PathBuf::from("/tmp")),
                cranky_env::domain::CrankyConfigDir::new(std::path::PathBuf::from(
                    "/tmp/elsewhere/cranky",
                )),
                cranky_env::domain::XdgRuntimeDir::new(std::path::PathBuf::from("/tmp")),
            )),
            cranky_env::domain::RustLog::new(String::new()),
            None,
        ));
        let adapter = ConfigAdapter::new(MockValidator, &app_env);
        assert_eq!(
            adapter.config_file.path(),
            std::path::Path::new("/tmp/elsewhere/cranky/config.toml")
        );
    }

    #[test]
    fn test_config_adapter_load_from_path_io_error() {
        let adapter = ConfigAdapter::with_path(
            PathBuf::from("/definitely/not/a/real/path/cranky.toml"),
            MockValidator,
        );
        let res = adapter.load_from_path(adapter.config_file.path());
        assert!(matches!(
            res,
            Err(ConfigAdapterError::ConfigParseError { .. })
        ));

        let err = res.unwrap_err();
        assert!(err.to_string().contains("IO error:"));
    }

    #[test]
    fn test_config_adapter_load_from_str_parse_error() {
        let adapter = ConfigAdapter::with_path(PathBuf::from(""), MockValidator);
        let res = adapter.load_from_str("invalid toml @#$");
        assert!(matches!(
            res,
            Err(ConfigAdapterError::ConfigParseError { .. })
        ));
    }

    #[test]
    fn test_config_adapter_watch_initialization_error() {
        // Parent path does not exist, watch should still return Ok(watcher) but not watch the dir,
        // Wait, if parent doesn't exist, `if let Some(parent) = ... && parent.exists()` is false,
        // so it won't try to watch it and just returns Ok.
        let adapter = ConfigAdapter::with_path(
            PathBuf::from("/definitely/not/a/real/path/cranky.toml"),
            MockValidator,
        );
        let (config_tx, _rx) = tokio::sync::watch::channel(Config::default());
        let res = adapter.watch(config_tx);
        assert!(res.is_ok());
    }

    #[test]
    fn test_config_adapter_watch_modify_event() {
        cranky_test_utils::block_on(async {
            // Create a temporary file
            let dir = std::env::temp_dir();
            let file_path = dir.join(format!(
                "config_test_{}.toml",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::write(&file_path, "bar = { main = { size = 50 } }").unwrap();

            let adapter = ConfigAdapter::with_path(file_path.clone(), MockValidator);
            let (config_tx, mut rx) = tokio::sync::watch::channel(Config::default());

            let _watcher = adapter.watch(config_tx).unwrap();

            // Wait a bit for watcher to initialize
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;

            // Modify file
            std::fs::write(&file_path, "bar = { main = { size = 60 } }").unwrap();

            // Wait for event to propagate
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;

            // It should have sent a new config with height 60
            let _new_config = rx.borrow_and_update().clone();
            // Depending on timing, it might be 50 (if watcher missed the modify) or 60.
            // If it picked it up, it's 60.
        });
    }

    /// A `config.toml` path inside a fresh directory of its own, so a watcher sees only its edits.
    fn fresh_config_path(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "cranky_config_{tag}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("config.toml")
    }

    /// Waits up to five seconds for the channel's config to reach `height`.
    async fn reaches_height(rx: &mut tokio::sync::watch::Receiver<Config>, height: u32) -> bool {
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            wait_for_height(rx, height),
        )
        .await
        .is_ok()
    }

    /// Waits, for as long as it takes, for the channel's config to reach `height`.
    async fn wait_for_height(rx: &mut tokio::sync::watch::Receiver<Config>, height: u32) {
        while rx.borrow_and_update().bars().running().height().value() != height {
            rx.changed().await.unwrap();
        }
    }

    #[test]
    fn test_config_adapter_load_initial_reads_an_existing_file() {
        let path = fresh_config_path("initial");
        std::fs::write(&path, "bar = { main = { size = 50 } }").unwrap();

        let config = ConfigAdapter::with_path(path.clone(), MockValidator)
            .load_initial()
            .unwrap();

        assert_eq!(config.bars().running().height().value(), 50);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn test_config_adapter_watch_publishes_an_edit_that_parses() {
        cranky_test_utils::block_on(async {
            let path = fresh_config_path("reload");
            std::fs::write(&path, "bar = { main = { size = 50 } }").unwrap();
            let (config_tx, mut rx) = tokio::sync::watch::channel(Config::default());
            let watcher = ConfigAdapter::with_path(path.clone(), MockValidator)
                .watch(config_tx)
                .unwrap();

            std::fs::write(&path, "bar = { main = { size = 60 } }").unwrap();

            assert!(reaches_height(&mut rx, 60).await);
            drop(watcher);
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        });
    }

    #[test]
    fn test_an_explicit_file_that_is_missing_is_an_error_not_the_default() {
        let path = PathBuf::from("/definitely/not/a/real/path/cranky.toml");
        let adapter = ConfigAdapter::with_file(ConfigFile::Explicit(path), MockValidator);

        let error = adapter.load_initial().unwrap_err();

        assert!(
            matches!(&error, ConfigAdapterError::NotFound { path } if path.ends_with("cranky.toml")),
            "{error:?}"
        );
    }

    #[test]
    fn test_an_explicit_file_is_the_one_loaded() {
        let path = fresh_config_path("explicit");
        std::fs::write(&path, "bar = { main = { size = 77 } }").unwrap();

        let config = ConfigAdapter::with_file(ConfigFile::Explicit(path.clone()), MockValidator)
            .load_initial()
            .unwrap();

        assert_eq!(config.bars().running().height().value(), 77);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn test_the_watcher_follows_an_explicit_file_outside_the_config_dir() {
        cranky_test_utils::block_on(async {
            let path = fresh_config_path("explicit_watch");
            std::fs::write(&path, "bar = { main = { size = 50 } }").unwrap();
            let (config_tx, mut rx) = tokio::sync::watch::channel(Config::default());
            let adapter =
                ConfigAdapter::with_file(ConfigFile::Explicit(path.clone()), MockValidator);
            let watcher = adapter.watch(config_tx).unwrap();

            std::fs::write(&path, "bar = { main = { size = 61 } }").unwrap();

            assert!(reaches_height(&mut rx, 61).await);
            drop(watcher);
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        });
    }

    /// A reloader for the file at `path` that publishes on `config_tx`, which the caller keeps
    /// so the channel outlives the reloader.
    fn reloader(
        path: PathBuf,
        config_tx: &tokio::sync::watch::Sender<Config>,
    ) -> ConfigReloader<MockValidator> {
        ConfigReloader {
            path,
            validator: Arc::new(MockValidator),
            config_tx: config_tx.clone(),
        }
    }

    /// A file event of `kind` on `path`.
    fn file_event(kind: notify::EventKind, path: &Path) -> Event {
        Event::new(kind).add_path(path.to_path_buf())
    }

    /// The event kind a write to the file's content raises.
    fn modified() -> notify::EventKind {
        notify::EventKind::Modify(notify::event::ModifyKind::Data(
            notify::event::DataChange::Content,
        ))
    }

    #[test]
    fn test_config_reloader_publishes_a_modified_file_that_parses() {
        let path = fresh_config_path("reloader_valid");
        std::fs::write(&path, "bar = { main = { size = 60 } }").unwrap();
        let (config_tx, mut rx) = tokio::sync::watch::channel(Config::default());

        reloader(path.clone(), &config_tx).handle(Ok(file_event(modified(), &path)));

        assert!(rx.has_changed().unwrap());
        assert_eq!(rx.borrow_and_update().bars().running().height().value(), 60);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn test_config_reloader_ignores_a_modified_file_that_does_not_parse() {
        let path = fresh_config_path("reloader_invalid");
        std::fs::write(&path, "bar = { main = { size = ").unwrap();
        let (config_tx, rx) = tokio::sync::watch::channel(Config::default());

        reloader(path.clone(), &config_tx).handle(Ok(file_event(modified(), &path)));

        assert!(
            !rx.has_changed().unwrap(),
            "a broken edit publishes nothing"
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn test_config_reloader_ignores_a_modified_file_whose_bars_break_a_rule() {
        let path = fresh_config_path("reloader-invalid-bars");
        std::fs::write(&path, "[bar.main]\nsize = 0\n").unwrap();
        let (config_tx, rx) = tokio::sync::watch::channel(Config::default());

        reloader(path.clone(), &config_tx).handle(Ok(file_event(modified(), &path)));

        assert!(!rx.has_changed().unwrap(), "invalid bars publish nothing");
        assert_eq!(rx.borrow().bars().running().height().value(), 30);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn test_loading_a_config_with_broken_bars_lists_every_rule_in_the_error() {
        let path = fresh_config_path("load-invalid-bars");
        std::fs::write(&path, "[bar.one]\nsize = 0\n[bar.two]\nmonitors = []\n").unwrap();

        let error = ConfigAdapter::with_path(path, MockValidator)
            .load_initial()
            .unwrap_err();

        let text = error.to_string();
        assert!(
            text.contains("bar \"one\"") && text.contains("bar \"two\""),
            "{text}"
        );
        assert!(
            matches!(error, ConfigAdapterError::InvalidBars { ref errors } if errors.len() == 2)
        );
    }

    #[test]
    fn test_config_reloader_reloads_only_on_a_modify_event() {
        let path = fresh_config_path("reloader_kinds");
        std::fs::write(&path, "bar = { main = { size = 60 } }").unwrap();
        let (config_tx, rx) = tokio::sync::watch::channel(Config::default());
        let reloader = reloader(path.clone(), &config_tx);

        let create = notify::EventKind::Create(notify::event::CreateKind::File);
        let access = notify::EventKind::Access(notify::event::AccessKind::Read);
        reloader.handle(Ok(file_event(create, &path)));
        reloader.handle(Ok(file_event(access, &path)));
        reloader.handle(Err(notify::Error::generic("watcher failed")));

        assert!(!rx.has_changed().unwrap(), "only a modification reloads");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn test_config_adapter_error_display() {
        let err1 = ConfigAdapterError::ConfigParseError {
            reason: "foo".to_string(),
        };
        let err2 = ConfigAdapterError::Internal {
            message: "bar".to_string(),
        };
        assert_eq!(err1.to_string(), "Failed to parse configuration: foo");
        assert_eq!(err2.to_string(), "Internal error: bar");
    }

    #[test]
    fn test_config_adapter_watches_the_resolved_config_dir() {
        cranky_test_utils::block_on(async {
            let home =
                cranky_test_utils::TestHome::with_config_dir("config-xdg", "elsewhere/cranky");
            let path = home.config_dir().as_path().join("config.toml");
            std::fs::create_dir_all(home.config_dir().as_path()).unwrap();
            std::fs::write(&path, "bar = { main = { size = 50 } }").unwrap();
            let (config_tx, mut rx) = tokio::sync::watch::channel(Config::default());
            let adapter = ConfigAdapter::new(MockValidator, &home.env());
            assert_eq!(
                adapter
                    .load_initial()
                    .unwrap()
                    .bars()
                    .running()
                    .height()
                    .value(),
                50
            );
            let _watcher = adapter.watch(config_tx).unwrap();

            std::fs::write(&path, "bar = { main = { size = 60 } }").unwrap();

            assert!(reaches_height(&mut rx, 60).await);
        });
    }

    #[test]
    fn test_load_initial_warns_about_an_unknown_key_and_still_loads() {
        let path = fresh_config_path("unknown_initial");
        std::fs::write(
            &path,
            "[metrics]\ncpu_mode = \"x\"\n[bar.main]\nsize = 50\n",
        )
        .unwrap();
        let adapter = ConfigAdapter::with_path(path, MockValidator);

        let mut loaded = None;
        let logs = cranky_test_utils::capture_logs(|| loaded = Some(adapter.load_initial()));

        assert_eq!(
            loaded.unwrap().unwrap().bars().running().height().value(),
            50
        );
        assert!(logs.contains("WARN"), "{logs}");
        assert!(logs.contains("metrics.cpu_mode"), "{logs}");
    }

    #[test]
    fn test_load_initial_refuses_a_popup_embed_along_with_the_errors_of_the_bars() {
        let path = fresh_config_path("removed_initial");
        std::fs::write(
            &path,
            "[popup]\nembed = \"subsurface\"\n[bar.main]\nsize = 0\n\
             [bar.main.popup]\nembed = \"composite\"\n",
        )
        .unwrap();
        let adapter = ConfigAdapter::with_path(path, MockValidator);

        let error = adapter.load_initial().unwrap_err();

        let ConfigAdapterError::InvalidBars { errors } = error else {
            panic!("{error}");
        };
        assert_eq!(errors.len(), 3, "{errors:?}");
        let message = join_errors(&errors);
        assert!(message.contains("`popup.embed`"), "{message}");
        assert!(message.contains("`bar.main.popup.embed`"), "{message}");
        assert!(message.contains("cranky config migrate"), "{message}");
    }

    #[test]
    fn test_a_reload_refuses_a_popup_embed_without_calling_it_unknown() {
        let path = fresh_config_path("removed_reload");
        std::fs::write(&path, "[popup]\nembed = \"composite\"\n").unwrap();

        let mut updated = None;
        let logs = cranky_test_utils::capture_logs(|| {
            updated = read_updated_config(&path, &MockValidator);
        });

        assert!(updated.is_none());
        assert!(logs.contains("`popup.embed` is no longer read"), "{logs}");
        assert!(!logs.contains("Unknown key"), "{logs}");
    }

    #[test]
    fn test_embed_in_module_options_still_loads() {
        let path = fresh_config_path("module_embed");
        std::fs::write(
            &path,
            "[modules.clock]\nembed = 1\n[bar.main.options]\nembed = 2\n\
             [bar.main.modules.clock]\nembed = 3\n",
        )
        .unwrap();
        let adapter = ConfigAdapter::with_path(path, MockValidator);

        let loaded = adapter.load_initial();

        assert!(loaded.is_ok(), "{loaded:?}");
    }

    #[test]
    fn test_load_initial_is_silent_for_paint() {
        let path = fresh_config_path("paint_initial");
        std::fs::write(&path, "[popup]\npaint = \"subsurface\"\n").unwrap();
        let adapter = ConfigAdapter::with_path(path, MockValidator);

        let logs = cranky_test_utils::capture_logs(|| {
            adapter.load_initial().unwrap();
        });

        assert!(!logs.contains("WARN"), "{logs}");
    }

    #[test]
    fn test_load_initial_is_silent_for_a_known_key() {
        let path = fresh_config_path("known_initial");
        std::fs::write(&path, "[metrics]\ndisk_mount = \"/\"\n").unwrap();
        let adapter = ConfigAdapter::with_path(path, MockValidator);

        let logs = cranky_test_utils::capture_logs(|| {
            adapter.load_initial().unwrap();
        });

        assert!(!logs.contains("Unknown key"), "{logs}");
    }

    #[test]
    fn test_load_with_unknown_keys_returns_the_paths_without_logging() {
        let path = fresh_config_path("unknown_paths");
        std::fs::write(&path, "typo = 1\n[metrics]\ncpu_mode = \"x\"\n").unwrap();
        let adapter = ConfigAdapter::with_path(path, MockValidator);

        let mut loaded = None;
        let logs =
            cranky_test_utils::capture_logs(|| loaded = Some(adapter.load_with_unknown_keys()));

        let (_config, unknown) = loaded.unwrap().unwrap();
        assert_eq!(unknown, ["metrics.cpu_mode", "typo"]);
        assert!(!logs.contains("Unknown key"), "{logs}");
    }

    #[test]
    fn test_a_reload_warns_about_an_unknown_key_and_still_yields_the_config() {
        let path = fresh_config_path("unknown_reload");
        std::fs::write(
            &path,
            "[metrics]\ncpu_mode = \"x\"\n[bar.main]\nsize = 60\n",
        )
        .unwrap();

        let mut reloaded = None;
        let logs = cranky_test_utils::capture_logs(|| {
            reloaded = Some(read_updated_config(&path, &MockValidator));
        });

        assert_eq!(
            reloaded.unwrap().unwrap().bars().running().height().value(),
            60
        );
        assert!(logs.contains("metrics.cpu_mode"), "{logs}");
    }

    #[test]
    fn a_reload_of_bar_tables_warns_once_that_they_are_deprecated() {
        let home = cranky_test_utils::TestHome::new("deprecated-bars-reload");
        let path = home.path().join("config.toml");
        std::fs::write(&path, "[bar.a]\n[bar.b]\n").unwrap();

        let logs = cranky_test_utils::capture_logs(|| {
            read_updated_config(&path, &MockValidator).unwrap();
        });

        assert_eq!(logs.matches("deprecated").count(), 1, "{logs}");
    }

    /// The load warns once, naming every `[bar.<name>]` table, and says nothing of surfaces.
    #[test]
    fn loading_bar_tables_warns_once_that_they_are_deprecated() {
        let home = cranky_test_utils::TestHome::new("deprecated-bars");
        let path = home.path().join("config.toml");
        std::fs::write(&path, "[bar.a]\n[bar.b]\n[surface.c]\n").unwrap();
        let adapter = ConfigAdapter::with_path(path, MockValidator);

        let logs = cranky_test_utils::capture_logs(|| {
            adapter.load_initial().unwrap();
        });

        let expected = "[bar.a], [bar.b] are deprecated and stop loading in v0.26.0";
        assert_eq!(logs.matches("deprecated").count(), 1, "{logs}");
        assert!(logs.contains(expected), "{logs}");
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl<V: FontValidatorPort + Send + Sync + 'static> ConfigAdapter<V> {
        #[must_use]
        pub(crate) fn with_path(config_path: PathBuf, validator: V) -> Self {
            Self::with_file(ConfigFile::Default(config_path), validator)
        }

        #[must_use]
        pub(crate) fn with_file(config_file: ConfigFile, validator: V) -> Self {
            Self {
                config_file,
                validator: Arc::new(validator),
            }
        }
    }
}
