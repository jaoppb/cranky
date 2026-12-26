//! The file watchers that reload module scripts, style sheets and images while the bar runs.

use super::BootError;
use super::log_style_watch_failed;
use crate::app::commands::{ChannelSystemSender, SystemCommand};
use cranky_env::domain::AppEnvironment;
use cranky_images::adapters::LoadingImageStore;
use cranky_images::domain::source::ImageSrc;
use cranky_render::styling::adapters::fs_loader::FsStyleLoader;
use cranky_render::styling::adapters::late_watcher::LateWatcher;
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::styling::ports::{StyleLoaderPort, StyleReloadSender};
use notify::Watcher;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::mpsc;

/// The watchers of the style sheets, the module scripts and libraries and the images, kept
/// alive while the bar runs.
///
/// Fields drop in declaration order: the scripts watcher first, then the styles one, as the
/// locals they replace did, and the images one.
pub(super) struct FileWatchers {
    _scripts: Box<dyn notify::Watcher>,
    _styles: Option<Box<dyn notify::Watcher>>,
    _images: Option<LateWatcher>,
}

/// Who hears about a changed file: the application, and the image store that holds the old
/// picture.
pub(super) struct ReloadTargets {
    system_tx: mpsc::Sender<SystemCommand>,
    images: LoadingImageStore,
}

impl ReloadTargets {
    pub(super) const fn new(
        system_tx: mpsc::Sender<SystemCommand>,
        images: LoadingImageStore,
    ) -> Self {
        Self { system_tx, images }
    }
}

/// The directories `embedded:` images are looked for in, the user's before the assets
/// directory's.
pub(super) fn image_dirs(app_env: &AppEnvironment) -> Vec<PathBuf> {
    let user = app_env.config_dir().images_dir();
    let assets = app_env
        .assets_dir()
        .map(cranky_env::domain::AssetsDir::images_dir);
    std::iter::once(user).chain(assets).collect()
}

/// Watches the style sheets, the module scripts and the images, every change asking for a
/// reload.
///
/// # Errors
///
/// Returns a [`BootError`] when the module script watcher cannot be created; the style watcher
/// and image watchers only log their failure.
pub(super) fn start_file_watchers(
    app_env: &Arc<AppEnvironment>,
    targets: ReloadTargets,
) -> Result<FileWatchers, BootError> {
    let ReloadTargets { system_tx, images } = targets;
    let images = watch_images(app_env, ReloadTargets::new(system_tx.clone(), images))
        .inspect_err(log_image_watch_failed)
        .ok();
    let styles = watch_builtin_styles(app_env, system_tx.clone());
    let scripts = crate::app::builtins::BuiltinModules::watch_scripts(
        Arc::new(ChannelSystemSender::new(system_tx)),
        app_env,
    )?;
    Ok(FileWatchers {
        _scripts: scripts,
        _styles: styles,
        _images: images,
    })
}

/// Watches the image directories, also those created later, forgetting each changed picture and
/// asking for a reload.
fn watch_images(app_env: &AppEnvironment, targets: ReloadTargets) -> notify::Result<LateWatcher> {
    let mut watcher = LateWatcher::new(
        move |result: notify::Result<notify::Event>| reload_images(result, &targets),
        notify::Config::default(),
    )?;
    for directory in image_dirs(app_env) {
        watcher.watch(&directory, notify::RecursiveMode::NonRecursive)?;
    }
    Ok(watcher)
}

fn reload_images(result: notify::Result<notify::Event>, targets: &ReloadTargets) {
    if let Ok(event) = result
        && !event.kind.is_access()
    {
        for path in event.paths {
            reload_image(&path, targets);
        }
    }
}

/// Forgets the picture of the file at `path` and asks for the modules to be drawn again,
/// dropping the request when the channel is full or closed.
fn reload_image(path: &Path, targets: &ReloadTargets) {
    if let Some(name) = path.file_name().and_then(|file_name| file_name.to_str()) {
        targets
            .images
            .forget(&ImageSrc::new(format!("embedded:{name}")));
        let _ = targets
            .system_tx
            .try_send(SystemCommand::ReloadImage(name.to_owned()));
    }
}

/// Logs that the image directories could not be watched.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_image_watch_failed(error: &notify::Error) {
    tracing::error!("Failed to watch image directories: {error}");
}

/// Watches the user style directory, asking `system_tx` to reload a modified sheet; a failed
/// watch is logged and gives no watcher.
fn watch_builtin_styles(
    app_env: &Arc<AppEnvironment>,
    system_tx: mpsc::Sender<SystemCommand>,
) -> Option<Box<dyn notify::Watcher>> {
    let style_loader = FsStyleLoader::new(app_env.clone());
    style_loader
        .watch_styles(style_reload_sender(system_tx))
        .inspect_err(log_style_watch_failed)
        .ok()
}

/// Forwards each modified sheet to `system_tx` as a style reload, dropped when the channel is
/// full or closed.
fn style_reload_sender(system_tx: mpsc::Sender<SystemCommand>) -> Arc<dyn StyleReloadSender> {
    Arc::new(move |sheet: StyleSheetName| {
        let _ = system_tx.try_send(SystemCommand::ReloadStyle(sheet));
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Every command `rx` receives until none arrives for two seconds.
    fn received(rx: &mut mpsc::Receiver<SystemCommand>) -> Vec<SystemCommand> {
        let mut commands = Vec::new();
        let mut quiet_since = Instant::now();
        while quiet_since.elapsed() < Duration::from_secs(2) {
            commands.extend(poll(rx).inspect(|_| quiet_since = Instant::now()));
        }
        commands
    }

    /// The command waiting on `rx`, or none after a 20 ms pause when there is not one.
    fn poll(rx: &mut mpsc::Receiver<SystemCommand>) -> Option<SystemCommand> {
        let command = rx.try_recv().ok();
        if command.is_none() {
            std::thread::sleep(Duration::from_millis(20));
        }
        command
    }

    #[test]
    fn test_a_modified_sheet_becomes_a_style_reload() {
        let (system_tx, mut system_rx) = mpsc::channel(4);
        let sheet = StyleSheetName::new("clock").unwrap();

        style_reload_sender(system_tx).reload_style(sheet.clone());

        assert_eq!(
            system_rx.try_recv().unwrap(),
            SystemCommand::ReloadStyle(sheet)
        );
    }

    /// Writes `text` into every file of `files`, creating its directory.
    fn write_all(files: &[std::path::PathBuf], text: &str) {
        for file in files {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
    }

    /// Fails unless `commands` reload the edited sheet, module and library, each as what it is.
    fn assert_reloads(commands: &[SystemCommand]) {
        let expected = [
            SystemCommand::ReloadStyle(StyleSheetName::new("clock").unwrap()),
            SystemCommand::ReloadModule("clock".into()),
            SystemCommand::LibraryChanged("options".into()),
        ];
        for command in expected {
            assert!(commands.contains(&command), "{command:?} in {commands:?}");
        }
        let library_as_module = SystemCommand::ReloadModule("options".into());
        assert!(!commands.contains(&library_as_module), "{commands:?}");
    }

    /// The watchers turn an edited sheet in the user directory into a style reload, an edited
    /// script into a module reload and an edited library into a library reload.
    #[test]
    fn test_file_watchers_reload_edited_sheets_and_scripts() {
        let home = cranky_test_utils::TestHome::new("bootstrap-watchers");
        let sheet = home.config_dir().styles_dir().join("clock.css");
        let script = home.config_dir().modules_dir().join("clock.lua");
        let library = home.config_dir().lib_dir().join("options.lua");
        let files = [sheet, script, library];
        write_all(&files, "-- before");
        let (system_tx, mut system_rx) = mpsc::channel(100);

        let targets = ReloadTargets::new(system_tx, store());
        let _watchers = start_file_watchers(&home.env(), targets).unwrap();
        write_all(&files, "-- edited");

        assert_reloads(&received(&mut system_rx));
    }

    fn store() -> LoadingImageStore {
        let fetcher = Arc::new(cranky_images::adapters::SystemFetcher::new(Vec::new()));
        cranky_test_utils::block_on(async { LoadingImageStore::new(fetcher) })
    }

    /// An image written into the user directory, even one created after the start, asks for a
    /// reload that names it.
    #[test]
    fn test_a_new_user_image_becomes_an_image_reload() {
        let home = cranky_test_utils::TestHome::new("bootstrap-image-watchers");
        let images = home.config_dir().images_dir();
        std::fs::create_dir_all(home.config_dir().as_path()).unwrap();
        let (system_tx, mut system_rx) = mpsc::channel(100);
        let targets = ReloadTargets::new(system_tx, store());
        let _watchers = start_file_watchers(&home.env(), targets).unwrap();

        write_all(&[images.join("cog.svg")], "<svg/>");

        let commands = received(&mut system_rx);
        let expected = SystemCommand::ReloadImage("cog.svg".to_owned());
        assert!(commands.contains(&expected), "{commands:?}");
    }

    #[test]
    fn test_the_users_images_come_before_the_assets_directory() {
        let home = cranky_test_utils::TestHome::new("bootstrap-image-dirs");
        let expected = vec![
            home.config_dir().images_dir(),
            home.assets_path().join("images"),
        ];
        assert_eq!(image_dirs(&home.assets_env()), expected);
    }
}
