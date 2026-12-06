//! The file watchers that reload module scripts and style sheets while the bar runs.

use super::BootError;
use super::log_style_watch_failed;
use crate::app::commands::{ChannelSystemSender, SystemCommand};
use crate::features::render::styling::adapters::fs_loader::FsStyleLoader;
use crate::features::render::styling::domain::StyleSheetName;
use crate::features::render::styling::ports::{StyleLoaderPort, StyleReloadSender};
use crate::shared::env::domain::AppEnvironment;
use std::sync::Arc;
use tokio::sync::mpsc;

/// The watchers of the style sheets and the module scripts, kept alive while the bar runs.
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

    /// The watchers turn an edited sheet in the user directory into a style reload and an edited
    /// script into a module reload.
    #[test]
    fn test_file_watchers_reload_edited_sheets_and_scripts() {
        let home = crate::test_utils::TestHome::new("bootstrap-watchers");
        let modules = home.config_dir().as_path().join("modules");
        let styles = home.config_dir().as_path().join("styles");
        std::fs::create_dir_all(&modules).unwrap();
        std::fs::create_dir_all(&styles).unwrap();
        std::fs::write(modules.join("clock.lua"), "-- before").unwrap();
        std::fs::write(styles.join("clock.css"), "/* before */").unwrap();
        let (system_tx, mut system_rx) = mpsc::channel(100);

        let _watchers = start_file_watchers(&home.env(), system_tx).unwrap();
        std::fs::write(styles.join("clock.css"), "/* edited */").unwrap();
        std::fs::write(modules.join("clock.lua"), "-- edited").unwrap();

        let commands = received(&mut system_rx);
        let clock = StyleSheetName::new("clock").unwrap();
        assert!(
            commands.contains(&SystemCommand::ReloadStyle(clock)),
            "{commands:?}"
        );
        assert!(
            commands.contains(&SystemCommand::ReloadModule("clock".into())),
            "{commands:?}"
        );
    }
}
