//! The file watchers that reload module scripts and style sheets while the bar runs.

use super::BootError;
use super::log_style_watch_failed;
use crate::app::commands::{ChannelSystemSender, SystemCommand};
use cranky_env::domain::AppEnvironment;
use cranky_render::styling::adapters::fs_loader::FsStyleLoader;
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::styling::ports::{StyleLoaderPort, StyleReloadSender};
use std::sync::Arc;
use tokio::sync::mpsc;

/// The watchers of the style sheets and the module scripts and libraries, kept alive while the
/// bar runs.
///
/// Fields drop in declaration order: the scripts watcher first, then the styles one, as the
/// locals they replace did.
pub(super) struct FileWatchers {
    _scripts: Box<dyn notify::Watcher>,
    _styles: Option<Box<dyn notify::Watcher>>,
}

/// Watches the style sheets and the module scripts, every change asking `system_tx` for a
/// reload.
///
/// # Errors
///
/// Returns a [`BootError`] when the module script watcher cannot be created; the style watcher
/// only logs its failure.
pub(super) fn start_file_watchers(
    app_env: &Arc<AppEnvironment>,
    system_tx: mpsc::Sender<SystemCommand>,
) -> Result<FileWatchers, BootError> {
    let styles = watch_builtin_styles(app_env, system_tx.clone());
    let scripts = crate::app::builtins::BuiltinModules::watch_scripts(
        Arc::new(ChannelSystemSender::new(system_tx)),
        app_env,
    )?;
    Ok(FileWatchers {
        _scripts: scripts,
        _styles: styles,
    })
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

        let _watchers = start_file_watchers(&home.env(), system_tx).unwrap();
        write_all(&files, "-- edited");

        assert_reloads(&received(&mut system_rx));
    }
}
