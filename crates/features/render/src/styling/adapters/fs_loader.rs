//! Loads, watches and composes the stylesheets modules declare.
//!
//! A sheet comes from `styles/` in the cranky config directory (user overrides), then from the
//! assets directory when `--assets-dir` names one, then from the copy embedded in the binary; the
//! first two directories are watched for hot reload, and a module's sheets are composed into one
//! resolver.

use super::late_watcher::LateWatcher;
use super::lightningcss::LightningPropertyReparser;
use crate::styling::domain::{
    CascadeOrigin, ComputedStyle, ElementQuery, InheritedStyle, Layer, StyleSheetName,
    StylingError, fold_matches,
};
use crate::styling::ports::{
    ParsedStyleSheetPort, StyleLoaderPort, StyleReloadSender, StyleResolverPort,
};
use cranky_assets::AssetOrigin;
use cranky_env::domain::{AppEnvironment, AssetsDir};
use notify::{Config, Event, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Reads style sheets from the user's directory, the assets directory or the binary.
#[derive(Debug)]
pub struct FsStyleLoader {
    app_env: Arc<AppEnvironment>,
}

impl FsStyleLoader {
    /// A loader reading through `app_env`.
    #[must_use]
    pub const fn new(app_env: Arc<AppEnvironment>) -> Self {
        Self { app_env }
    }

    /// The directories whose sheets can be loaded from disk: the user's overrides, and the
    /// assets directory's when there is one.
    fn watched_dirs(&self) -> Vec<PathBuf> {
        let user = self.app_env.config_dir().styles_dir();
        let assets = self.app_env.assets_dir().map(AssetsDir::styles_dir);
        std::iter::once(user).chain(assets).collect()
    }
}

impl StyleLoaderPort for FsStyleLoader {
    fn load_stylesheet(&self, name: &StyleSheetName) -> Result<String, StylingError> {
        if let Some(asset) = cranky_assets::stylesheet(&self.app_env, name.as_str()) {
            log_loaded(name, asset.origin());
            return Ok(asset.source().to_owned());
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
        Ok(Box::new(self.late_watcher(command_tx)?))
    }
}

impl FsStyleLoader {
    /// A watcher over the style directories, which asks `command_tx` to reload the sheets that
    /// change, and also watches a directory created after it started.
    fn late_watcher(
        &self,
        command_tx: Arc<dyn StyleReloadSender>,
    ) -> Result<LateWatcher, StylingError> {
        let mut watcher = LateWatcher::new(
            move |res: notify::Result<Event>| reload_modified_sheets(res, command_tx.as_ref()),
            Config::default(),
        )
        .map_err(|error| {
            StylingError::LoaderError(format!("Failed to create style watcher: {error}"))
        })?;
        for dir in self.watched_dirs() {
            let _ = watcher.watch(&dir, RecursiveMode::NonRecursive);
        }
        Ok(watcher)
    }
}

/// Logs that sheet `name` was loaded from `origin`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_loaded(name: &StyleSheetName, origin: &AssetOrigin) {
    tracing::debug!(stylesheet = %name.as_str(), source = origin.label(), path = ?origin.path(), "Loaded stylesheet");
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

/// Resolves an element's style from the sheets a module declared, in order.
pub struct CompositeStyleResolver {
    stylesheets: Vec<Box<dyn ParsedStyleSheetPort>>,
    reparser: LightningPropertyReparser,
}

impl std::fmt::Debug for CompositeStyleResolver {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CompositeStyleResolver")
            .field("stylesheets", &self.stylesheets.len())
            .finish_non_exhaustive()
    }
}

impl CompositeStyleResolver {
    /// A resolver over `stylesheets`, which a later sheet overrides.
    #[must_use]
    pub fn new(stylesheets: Vec<Box<dyn ParsedStyleSheetPort>>) -> Self {
        Self {
            stylesheets,
            reparser: LightningPropertyReparser::default(),
        }
    }
}

impl StyleResolverPort for CompositeStyleResolver {
    fn resolve_style(
        &self,
        query: &ElementQuery<'_>,
        inherited: &InheritedStyle,
    ) -> (ComputedStyle, InheritedStyle) {
        // "base" is the one shared origin sheet, always loaded first by the
        // registry; every other composed sheet is the module's own. Cascade
        // layer order beats specificity, so base stays overridable by
        // construction rather than by (previously accidental) load order.
        let matches = self
            .stylesheets
            .iter()
            .enumerate()
            .flat_map(|(sheet_index, sheet)| {
                let origin = origin_of(sheet.as_ref(), sheet_index);
                let rule_matches = sheet.matching_rules(query).into_iter();
                rule_matches.map(move |rule_match| rule_match.into_matched(origin))
            })
            .collect();
        fold_matches(matches).collapse(inherited, &self.reparser)
    }
}

/// Where `sheet`, composed at `sheet_index`, sits in the cascade: the base layer for the shared
/// `base` sheet, the module layer for every other one.
fn origin_of(sheet: &dyn ParsedStyleSheetPort, sheet_index: usize) -> CascadeOrigin {
    let layer = if sheet.name().as_str() == "base" {
        Layer::BASE
    } else {
        Layer::MODULE
    };
    CascadeOrigin::new(layer, u32::try_from(sheet_index).unwrap_or(u32::MAX))
}

/// Asks for a reload of every sheet a modify event touched; errors and other events are ignored.
fn reload_modified_sheets(result: notify::Result<Event>, command_tx: &dyn StyleReloadSender) {
    if let Ok(event) = result
        && event.kind.is_modify()
    {
        for path in event.paths {
            reload_sheet_at(&path, command_tx);
        }
    }
}

/// Asks for a reload of the sheet stored at `path`, if its file stem is a valid sheet name.
fn reload_sheet_at(path: &Path, command_tx: &dyn StyleReloadSender) {
    if let Some(stem) = path.file_stem().and_then(|file_stem| file_stem.to_str()) {
        log_sheet_modified(path);
        if let Ok(sheet_name) = StyleSheetName::new(stem) {
            command_tx.reload_style(sheet_name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use cranky_test_utils::TestHome;
    use std::fs;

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
        for name in cranky_embedded::styles::names() {
            assert_eq!(
                load(&home, name).unwrap(),
                cranky_embedded::styles::source(name).unwrap(),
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

    /// A user style directory created after the watch started is watched: a sheet written into
    /// it reloads, with no restart.
    #[test]
    fn watching_reloads_a_sheet_in_a_user_style_directory_created_after_start() {
        let home = TestHome::new("styling-late");
        let user = home.config_dir().as_path().join("styles");
        let (tx, rx) = std::sync::mpsc::channel();
        let sender = move |name: StyleSheetName| {
            let _ = tx.send(name);
        };
        let watcher = FsStyleLoader::new(home.env())
            .late_watcher(Arc::new(sender))
            .unwrap();

        fs::create_dir_all(&user).unwrap();
        assert!(watcher.wait_settled(std::time::Duration::from_secs(30)));
        write_style(&user, "clock", "/* written */");

        let name = rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        assert_eq!(name.as_str(), "clock");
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

    fn assets_styles(home: &TestHome) -> std::path::PathBuf {
        home.assets_path().join("styles")
    }

    fn load_with_assets(home: &TestHome, name: &str) -> Result<String, StylingError> {
        FsStyleLoader::new(home.assets_env()).load_stylesheet(&StyleSheetName::new(name)?)
    }

    #[test]
    fn a_stylesheet_comes_from_the_user_then_the_assets_dir_then_the_binary() {
        let home = TestHome::new("styling-assets");
        let embedded = cranky_embedded::styles::source("clock").unwrap();
        assert_eq!(load_with_assets(&home, "clock").unwrap(), embedded);

        write_style(&assets_styles(&home), "clock", "/* assets */");
        assert_eq!(load_with_assets(&home, "clock").unwrap(), "/* assets */");

        write_style(
            &home.config_dir().as_path().join("styles"),
            "clock",
            "/* user */",
        );
        assert_eq!(load_with_assets(&home, "clock").unwrap(), "/* user */");
    }

    #[test]
    fn a_sheet_missing_from_the_assets_dir_falls_back_to_the_binary() {
        let home = TestHome::new("styling-assets-fallback");
        write_style(&assets_styles(&home), "other", "/* other */");

        assert_eq!(
            load_with_assets(&home, "base").unwrap(),
            cranky_embedded::styles::source("base").unwrap()
        );
    }

    #[test]
    fn watching_reloads_a_sheet_modified_in_the_assets_dir() {
        let home = TestHome::new("styling-assets-watch");
        write_style(&assets_styles(&home), "clock", "/* before */");
        let (tx, rx) = std::sync::mpsc::channel();
        let sender = move |name: StyleSheetName| {
            let _ = tx.send(name);
        };
        let _watcher = FsStyleLoader::new(home.assets_env())
            .watch_styles(Arc::new(sender))
            .unwrap();

        write_style(&assets_styles(&home), "clock", "/* after */");

        let names = reloads(&rx, std::time::Duration::from_secs(2));
        assert!(names.contains(&"clock".to_owned()), "{names:?}");
    }

    #[test]
    fn watching_starts_when_the_assets_dir_has_no_styles_folder() {
        let home = TestHome::new("styling-assets-watch-empty");
        fs::create_dir_all(home.assets_path()).unwrap();
        let sender = |_: StyleSheetName| {};
        assert!(
            FsStyleLoader::new(home.assets_env())
                .watch_styles(Arc::new(sender))
                .is_ok()
        );
    }
}
