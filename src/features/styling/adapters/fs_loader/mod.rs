//! Loads, watches and composes the stylesheets modules declare.
//!
//! A sheet comes from `styles/` in the cranky config directory (user overrides), then the copy
//! embedded in the binary; the user directory is watched for hot reload, and a module's sheets are
//! composed into one resolver.

pub mod composite;
mod watch;

use crate::features::styling::domain::{StyleSheetName, StylingError};
use crate::features::styling::ports::{StyleLoaderPort, StyleReloadSender};
use crate::shared::env::domain::AppEnvironment;
use notify::Event;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use watch::{reload_modified_sheets, watch_if_present};

pub(crate) use composite::CompositeStyleResolver;

pub(crate) struct FsStyleLoader {
    app_env: Arc<AppEnvironment>,
}

impl FsStyleLoader {
    #[must_use]
    pub(crate) const fn new(app_env: Arc<AppEnvironment>) -> Self {
        Self { app_env }
    }

    /// The directory of the user's overriding sheets, `styles/` under the cranky config directory.
    fn user_styles_dir(&self) -> PathBuf {
        self.app_env.config_dir().as_path().join("styles")
    }

    /// Reads sheet `name` from the user directory, logging where it was found.
    fn read_from_disk(&self, name: &StyleSheetName) -> Option<String> {
        let path = self.user_styles_dir().join(format!("{name}.css"));
        let content = fs::read_to_string(&path).ok()?;
        log_loaded_from_disk(name, "user_config", &path);
        Some(content)
    }
}

impl StyleLoaderPort for FsStyleLoader {
    fn load_stylesheet(&self, name: &StyleSheetName) -> Result<String, StylingError> {
        if let Some(content) = self.read_from_disk(name) {
            return Ok(content);
        }
        if let Some(content) = crate::shared::embedded::styles::source(name.as_str()) {
            log_loaded_embedded(name);
            return Ok(content.to_string());
        }
        log_not_found(name);
        Err(StylingError::LoaderError(format!(
            "Stylesheet '{name}' not found"
        )))
    }

    fn watch_styles(
        &self,
        command_tx: Arc<dyn StyleReloadSender>,
    ) -> Result<Box<dyn notify::Watcher>, StylingError> {
        let user_dir = self.user_styles_dir();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            reload_modified_sheets(res, command_tx.as_ref());
        })
        .map_err(|error| {
            StylingError::LoaderError(format!("Failed to create style watcher: {error}"))
        })?;
        watch_if_present(&mut watcher, &user_dir);
        Ok(Box::new(watcher))
    }
}

/// Logs that sheet `name` was loaded from `path`, found in the directory `source` names.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_loaded_from_disk(name: &StyleSheetName, source: &str, path: &Path) {
    tracing::debug!(stylesheet = %name.as_str(), source = source, path = ?path, "Loaded stylesheet");
}

/// Logs that sheet `name` fell back to its embedded copy.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_loaded_embedded(name: &StyleSheetName) {
    tracing::debug!(stylesheet = %name.as_str(), source = "embedded_builtin", "Loaded stylesheet");
}

/// Logs that sheet `name` exists in no search path.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_not_found(name: &StyleSheetName) {
    tracing::warn!(stylesheet = %name.as_str(), "Stylesheet not found in any search path");
}

/// Logs that the sheet at `path` changed on disk.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_sheet_modified(path: &Path) {
    tracing::debug!("Stylesheet modified: {:?}", path);
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_utils::TestHome;

    #[test]
    fn test_load_stylesheet_fallback() {
        let home = TestHome::new("styling");
        let loader = FsStyleLoader::new(home.env());
        let base = loader
            .load_stylesheet(&StyleSheetName::new("base").unwrap())
            .unwrap();
        assert!(base.contains("bar {"));
    }

    fn write_style(dir: &std::path::Path, name: &str, content: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(format!("{name}.css")), content).unwrap();
    }

    fn load(home: &TestHome, name: &str) -> Result<String, StylingError> {
        FsStyleLoader::new(home.env()).load_stylesheet(&StyleSheetName::new(name)?)
    }

    #[test]
    fn user_stylesheet_wins_over_the_embedded_one() {
        let home = TestHome::new("styling");
        assert!(load(&home, "base").unwrap().contains("bar {"));

        write_style(
            &home.config_dir().as_path().join("styles"),
            "base",
            "/* user */",
        );
        assert_eq!(load(&home, "base").unwrap(), "/* user */");
    }

    #[test]
    fn stylesheet_found_nowhere_is_reported_missing_by_name() {
        let home = TestHome::new("styling");
        assert!(matches!(
            load(&home, "mine"),
            Err(StylingError::LoaderError(message)) if message.contains("mine")
        ));
    }

    #[test]
    fn stylesheet_with_no_builtin_is_loaded_from_disk() {
        let home = TestHome::new("styling");
        write_style(
            &home.config_dir().as_path().join("styles"),
            "mine",
            "/* mine */",
        );
        assert_eq!(load(&home, "mine").unwrap(), "/* mine */");
    }

    /// Starts watching `home`'s style directories, returning the watcher and the sheet names
    /// it asks to reload.
    fn watch(
        home: &TestHome,
    ) -> (
        Box<dyn notify::Watcher>,
        std::sync::mpsc::Receiver<StyleSheetName>,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        let sender = move |name: StyleSheetName| {
            let _ = tx.send(name);
        };
        let watcher = FsStyleLoader::new(home.env())
            .watch_styles(Arc::new(sender))
            .unwrap();
        (watcher, rx)
    }

    /// Every sheet name received until none arrives for `wait`, in order.
    fn reloads(
        rx: &std::sync::mpsc::Receiver<StyleSheetName>,
        wait: std::time::Duration,
    ) -> Vec<String> {
        let mut names = Vec::new();
        while let Ok(name) = rx.recv_timeout(wait) {
            names.push(name.as_str().to_owned());
        }
        names
    }

    #[test]
    fn watching_reloads_a_sheet_modified_in_the_user_style_directory() {
        let home = TestHome::new("styling");
        let user = home.config_dir().as_path().join("styles");
        write_style(&user, "clock", "/* before */");
        let (_watcher, rx) = watch(&home);

        write_style(&user, "clock", "/* after */");

        let names = reloads(&rx, std::time::Duration::from_secs(2));
        assert!(names.contains(&"clock".to_owned()), "{names:?}");
    }

    /// Every builtin sheet loads from an empty home, and loading creates nothing under it.
    #[test]
    fn every_builtin_stylesheet_loads_from_an_empty_home_without_writing_to_it() {
        let home = TestHome::new("styling-empty");
        for name in crate::shared::embedded::styles::names() {
            assert_eq!(
                load(&home, name).unwrap(),
                crate::shared::embedded::styles::source(name).unwrap(),
                "{name}"
            );
        }
        assert!(home.is_empty());
    }

    #[test]
    fn watching_ignores_removals_creations_and_names_that_are_not_sheet_names() {
        let home = TestHome::new("styling");
        let user = home.config_dir().as_path().join("styles");
        write_style(&user, "gone", "/* gone */");
        let (_watcher, rx) = watch(&home);

        fs::remove_file(user.join("gone.css")).unwrap();
        // Created but never written: a create event, no modification.
        fs::File::create(user.join("touched.css")).unwrap();
        write_style(&user, "not.a.sheet", "/* odd */");
        write_style(&user, "kept", "/* kept */");

        let names = reloads(&rx, std::time::Duration::from_secs(2));
        assert!(names.iter().all(|name| name == "kept"), "{names:?}");
        assert_ne!(names, Vec::<String>::new());
    }

    #[test]
    fn watching_starts_even_when_no_style_directory_exists() {
        let home = TestHome::new("styling");
        // `watch` fails the test when `watch_styles` returns an error.
        let _started = watch(&home);
    }

    #[test]
    fn user_stylesheet_is_read_from_the_resolved_config_dir() {
        let home = TestHome::with_config_dir("styling-xdg", "elsewhere/cranky");
        write_style(
            &home.path().join("elsewhere/cranky/styles"),
            "base",
            "/* moved */",
        );

        assert_eq!(load(&home, "base").unwrap(), "/* moved */");
    }

    #[test]
    fn watching_follows_the_resolved_config_dir() {
        let home = TestHome::with_config_dir("styling-xdg-watch", "elsewhere/cranky");
        let user = home.config_dir().as_path().join("styles");
        fs::create_dir_all(&user).unwrap();
        let (_watcher, rx) = watch(&home);

        write_style(&user, "clock", "/* moved */");

        let names = reloads(&rx, std::time::Duration::from_secs(2));
        assert!(names.contains(&"clock".to_owned()), "{names:?}");
    }
}
