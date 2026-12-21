//! The crash report of a panicking bar, in one test because the hook and the list of what it did
//! are process-wide: the hook is installed on a temp directory, a module actor around a port that
//! panics in `render` is run, and then more panics follow in order, up to the limit.

#[cfg(test)]
mod crash_report {
    use cranky::app::{CrashOutcome, crash_entries, install_crash_hook};
    use cranky_config::domain::Config;
    use cranky_events::signals::SignalHub;
    use cranky_module_runtime::application::{ModuleActor, ModuleContext};
    use cranky_module_runtime::domain::{RenderServices, current_module};
    use cranky_module_runtime::ports::{ModuleHandles, ModuleSenders};
    use cranky_module_runtime::test_support::{
        ChannelDisplaySender, ChannelLayoutSender, ChannelUiSender, MockCanvasFactory,
        PanickingModulePort, RecordingSurfaceManager,
    };
    use cranky_primitives::geometry::Scale;
    use cranky_primitives::{BarName, ModuleId, ModuleKey, MonitorId};
    use cranky_render::styling::adapters::fs_loader::CompositeStyleResolver;
    use cranky_render::vdom::adapters::DefaultVdomDiffAdapter;
    use cranky_test_utils::{TestHome, block_on};
    use std::collections::HashMap;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use tokio::sync::watch;
    use tokio::task::JoinHandle;

    const MODULE: ModuleId = ModuleId::new(11);

    /// Spawns the actor of module `MODULE`, `main/clock`, whose port panics in `render` once the
    /// hub reports an output to render on.
    fn spawn_panicking_module() -> JoinHandle<()> {
        let hub = Arc::new(SignalHub::new(Config::default()));
        hub.monitor_scales_tx()
            .send_replace(HashMap::from([(MonitorId::new("DP-1"), Scale::new(1.0))]));
        let (layout_tx, _layout_events) = std::sync::mpsc::channel();
        let (display_tx, _display_commands) = std::sync::mpsc::channel();
        let (ui_tx, _ui_commands) = std::sync::mpsc::channel();
        let senders = ModuleSenders::new(
            Arc::new(ChannelLayoutSender::new(layout_tx)),
            Arc::new(ChannelDisplaySender::new(display_tx)),
            Arc::new(ChannelUiSender::new(ui_tx)),
        );
        let handles =
            ModuleHandles::new(hub, Arc::new(RecordingSurfaceManager::default()), senders);
        let (_bounds, layout_rx) = watch::channel(HashMap::new());
        let key = ModuleKey::from_name(BarName::new("main").unwrap(), "clock");
        let context = ModuleContext::new(MODULE, handles, layout_rx).with_key(key);
        let services = RenderServices::new(
            MockCanvasFactory,
            Arc::new(CompositeStyleResolver::new(vec![])),
            Arc::new(DefaultVdomDiffAdapter::new()),
        );
        let port = Box::new(PanickingModulePort::new("the clock exploded"));
        ModuleActor::new(port, context, services).spawn()
    }

    /// Panics on a task of its own, outside any module actor, and returns once it has ended.
    async fn panic_outside_any_module(message: &'static str) {
        let outcome = tokio::spawn(async move { assert!(message.is_empty(), "{message}") }).await;
        assert!(outcome.unwrap_err().is_panic());
    }

    /// The reports in `directory`, oldest name first.
    fn reports(directory: &Path) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
            .collect();
        found.sort();
        found
    }

    fn text_of(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    /// A panic in a module's actor: its report names the module and the list holds its id and path.
    async fn step_module_panic(directory: &Path) {
        let outcome = spawn_panicking_module().await;

        assert!(outcome.unwrap_err().is_panic());
        let written = reports(directory);
        assert_eq!(written.len(), 1);
        assert_names_the_module(&text_of(&written[0]));
        assert_listed_with_path(&written[0]);
        assert_eq!(current_module(), None, "the guard clears on unwind");
    }

    fn assert_names_the_module(text: &str) {
        assert!(text.contains("\nmodule: main/clock\n"), "{text}");
        assert!(text.contains("\nmessage: the clock exploded\n"), "{text}");
    }

    fn assert_listed_with_path(path: &Path) {
        let entries = crash_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].module(), Some(MODULE));
        assert_eq!(
            entries[0].outcome(),
            &CrashOutcome::Written(path.to_path_buf())
        );
    }

    /// A panic outside any module is reported as `unknown`.
    async fn step_panic_outside_a_module(directory: &Path) {
        panic_outside_any_module("outside").await;

        let written = reports(directory);
        assert_eq!(written.len(), 2);
        let unknown = written
            .iter()
            .filter(|path| text_of(path).contains("\nmodule: unknown\n"));
        assert_eq!(unknown.count(), 1);
        assert_eq!(crash_entries()[1].module(), None);
    }

    /// With the directory unwritable the task still ends with a panic, nothing is written and the
    /// entry says why; the mode is restored after.
    async fn step_unwritable_directory(directory: &Path) {
        set_mode(directory, 0o500);

        panic_outside_any_module("unwritable").await;

        set_mode(directory, 0o700);
        assert_eq!(reports(directory).len(), 2);
        let entries = crash_entries();
        assert_eq!(entries.len(), 3);
        let CrashOutcome::NotWritten(reason) = entries[2].outcome() else {
            panic!("expected no report: {entries:?}");
        };
        assert!(reason.starts_with("write failed: "), "{reason}");
    }

    fn set_mode(directory: &Path, mode: u32) {
        std::fs::set_permissions(directory, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Panics 4 and 5 are written; the 6th adds no file and no entry.
    async fn step_the_limit(directory: &Path) {
        panic_outside_any_module("fourth").await;
        panic_outside_any_module("fifth").await;
        assert_eq!(reports(directory).len(), 4);
        assert_eq!(crash_entries().len(), 5);

        panic_outside_any_module("sixth").await;

        assert_eq!(reports(directory).len(), 4);
        assert_eq!(crash_entries().len(), 5);
    }

    #[test]
    fn test_a_panicking_bar_leaves_a_report_until_the_limit() {
        let home = TestHome::new("crash-report");
        let directory = home.path().to_path_buf();
        install_crash_hook(Some(directory.clone()));

        block_on(async {
            step_module_panic(&directory).await;
            step_panic_outside_a_module(&directory).await;
            step_unwritable_directory(&directory).await;
            step_the_limit(&directory).await;
        });
    }
}
