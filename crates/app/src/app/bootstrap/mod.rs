//! Composition root: reads the environment, builds every adapter and the
//! application, and drives it until it exits.

mod channels;
mod coalesce;
mod control;
mod error;
mod log_queue;
mod notifications;
mod secondary;
mod shutdown;
mod store;
mod tracing_setup;
mod watchers;

use crate::app::cli::{
    Cli, Command, Eject, FAILED, Format, Inspect, Migrate, Report, VALID, render_instances,
    render_notifications, render_stats,
};
use crate::app::state::CrankyApp;
use crate::app::stats_recorder::{self, RecorderHandle};
use channels::BootChannels;
use cranky_canvas::adapters::font::CosmicFontValidatorAdapter;
use cranky_config::adapters::ConfigAdapter;
use cranky_control::domain::ControlCommand;
use cranky_control::instances::Answer;
use cranky_env::domain::AppEnvironment;
use cranky_env::ports::EnvironmentPort;
use cranky_events::signals::SignalHub;
use cranky_events::state::notification_command::NotificationCommand;
use cranky_images::adapters::{LoadingImageStore, SystemFetcher};
use cranky_images::domain::shelf::PictureShelf;
use cranky_module_runtime::ports::LayoutEvent;
use cranky_render::layout_engine::domain::DisplayCommand;
use cranky_render::styling::domain::StylingError;
use cranky_render::vdom::domain::UiCommand;
use cranky_store::adapters::FileStore;
use cranky_wayland::adapters::wayland::WaylandAdapter;
pub use error::BootError;
use secondary::init_secondary_adapters;
use shutdown::StopSignal;
use std::io::Write;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};
use tracing::{error, info, info_span};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_setup::init_tracing;
pub(in crate::app) use tracing_setup::prepare_state_dir;
use watchers::{ReloadTargets, start_file_watchers};

/// The application the bar runs: the module registry, the tiny-skia canvas factory and the
/// senders of the boot channels.
type BarApp = CrankyApp<
    crate::app::registry::ModuleRegistry,
    cranky_canvas::adapters::tiny_skia::TinySkiaCanvasFactory,
    mpsc::Sender<LayoutEvent>,
    mpsc::Sender<DisplayCommand>,
    mpsc::Sender<UiCommand>,
    crate::app::registry::WatchLayoutSender,
>;

/// A step of the bar still to run. It is boxed because the watchers it holds across its awaits are
/// not `Send`, which `clippy::future_not_send` rejects of an `async fn` or an `impl Future`, and
/// because the future is large.
type BootFuture<'a> = std::pin::Pin<Box<dyn Future<Output = Result<(), BootError>> + 'a>>;

/// Parses the command line, then runs its command: the bar, on a single-threaded Tokio runtime
/// until the application loop exits.
///
/// # Errors
///
/// Returns a [`BootError`] when a boot-fatal step fails: building the
/// runtime, reading the environment or the command line, loading or watching the configuration,
/// connecting to Wayland, building the application, watching the scripts, or
/// the application loop.
pub fn run() -> Result<(), BootError> {
    let cli = Cli::from_process();
    match cli.command() {
        Command::Run => run_bar(&cli),
        Command::Control(command) => send_control_command(&cli, command),
        Command::Events(topics) => run_events(&cli, topics),
        Command::Instances(format) => run_instances(&cli, *format),
        Command::Stats(name, format) => run_stats(&cli, name.as_deref(), *format),
        Command::Notifications(command, format) => {
            run_notifications(&cli, command.clone(), *format)
        }
        Command::Store(command) => store::run(&cli, command),
        Command::Inspect(inspect) => run_inspect(&cli, *inspect),
        Command::Eject(eject) => run_eject(&cli, eject),
        Command::Check(format) => run_check(&cli, *format),
        Command::Migrate(migrate) => run_migrate(&cli, *migrate),
    }
}

/// Sends `command` to the running bar, in the environment the command line `cli` adjusts.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment cannot be read, no bar listens on the instance's
/// socket, or the bar refuses the command.
fn send_control_command(cli: &Cli, command: &ControlCommand) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let app_env = cli.apply(env_adapter.read_environment()?)?;
    control::send_command(&app_env, command)
}

/// Streams the events of `topics` from the running bar to stdout until it goes away.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment cannot be read, no bar listens on the
/// instance's socket, the bar refuses the topics or closes the connection, or stdout cannot be
/// written.
fn run_events(cli: &Cli, topics: &[String]) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let app_env = cli.apply(env_adapter.read_environment()?)?;
    control::stream_events(&app_env, topics)
}

/// Asks the running bar for its module instances and prints them as `format` says.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment cannot be read, no bar listens on the instance's
/// socket, or the bar refuses the query.
fn run_instances(cli: &Cli, format: Format) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let app_env = cli.apply(env_adapter.read_environment()?)?;
    let answer = control::request_answer(&app_env, &ControlCommand::ModuleInstances)?;
    let Answer::Instances(instances) = answer else {
        return Ok(());
    };
    print_output(&render_instances(&instances, format))
}

/// Asks the running bar for the counters of the modules called `name`, or of every module, and
/// prints them as `format` says.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment cannot be read, no bar listens on the instance's
/// socket, or the bar refuses the query; a bar too old to know the command is reported as such.
fn run_stats(cli: &Cli, name: Option<&str>, format: Format) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let app_env = cli.apply(env_adapter.read_environment()?)?;
    let command = ControlCommand::ModuleStats(name.map(str::to_owned));
    let answer = control::request_answer(&app_env, &command).map_err(error::older_bar)?;
    let Answer::Stats(stats) = answer else {
        return Ok(());
    };
    print_output(&render_stats(&stats, format))
}

/// Asks the notification service of the running bar to do `command` and prints its answer as
/// `format` says.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment cannot be read, no bar listens on the instance's
/// socket, or the command is refused: notifications are not received, or the id is not open.
fn run_notifications(
    cli: &Cli,
    command: NotificationCommand,
    format: Format,
) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let app_env = cli.apply(env_adapter.read_environment()?)?;
    let command = ControlCommand::Notifications(command);
    let answer = control::request_answer(&app_env, &command)
        .map_err(error::older_bar_without_notifications)?;
    print_output(&render_notifications(&answer, format))
}

/// Runs the bar with the environment the command line `cli` adjusts, until it fails or a stop
/// signal asks it to go.
///
/// # Errors
///
/// Returns a [`BootError`] on the failures [`run`] lists, or [`BootError::Signals`] when the stop
/// signals cannot be handled.
fn run_bar(cli: &Cli) -> Result<(), BootError> {
    // First, so a signal during boot is handled and a frozen bar still dies on its deadline.
    let stop = shutdown::install()?;
    block_on_then_detach(build_runtime()?, run_until_stopped(cli, stop))
}

/// Starts the logs, runs the bar until it ends or `stop` resolves, and logs how it ended.
///
/// Its last act is the shutdown point: the log guard is dropped right after the last line, which
/// flushes the file. A stop on a signal is a success.
fn run_until_stopped(cli: &Cli, stop: oneshot::Receiver<StopSignal>) -> BootFuture<'_> {
    Box::pin(async move {
        let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
        let app_env = Arc::new(cli.apply(env_adapter.read_environment()?)?);

        let guard = init_tracing(&app_env);
        crate::app::install_crash_hook(prepare_state_dir(&app_env).ok());

        let main_span = info_span!("cranky_main");
        let _main_enter = main_span.enter();

        info!("Starting Cranky bar (Hexagonal + Reactive)...");

        // Held outside `boot`, which a signal drops, so what is pending is still written.
        // The script engines open the owners at each module's first `sys.store` call, the
        // notification service its own when it starts.
        let store = Arc::new(FileStore::new(&app_env.state_dir()));

        // What fails from here on is logged, so `cranky.log` keeps it when stderr goes nowhere.
        // The recorder is a task of its own that `boot` puts here, because a signal drops `boot`
        // and the app with it, and the last interval of the stats is still to be written.
        let mut recorder = None;
        let outcome = until_stopped(boot(&app_env, &mut recorder, store.clone()), stop).await;
        finish_recorder(recorder).await;
        store.stop();
        shutdown_point(&outcome, guard);
        outcome
    })
}

/// Has the stats recorder, if it was started, write its partial interval and stop; it comes
/// before the last log lines, so what it logs is kept.
async fn finish_recorder(recorder: Option<RecorderHandle>) {
    if let Some(recorder) = recorder {
        recorder.finish().await;
    }
}

/// What the bar does last: logs the failure of `outcome` if any, then the closing line, then drops
/// the log `guard`, which flushes the file.
fn shutdown_point(outcome: &Result<(), BootError>, guard: Option<WorkerGuard>) {
    log_boot_failure(outcome);
    log_stopped();
    drop(guard);
}

/// Runs `boot` until it ends, or until `stop` resolves with a signal, which is logged and ends
/// the bar with success; `boot` is dropped then, wherever it was awaiting.
///
/// A `stop` whose sender went away never resolves: the signal thread dying is not a stop.
async fn until_stopped(
    boot: impl Future<Output = Result<(), BootError>>,
    stop: oneshot::Receiver<StopSignal>,
) -> Result<(), BootError> {
    tokio::select! {
        outcome = boot => outcome,
        signal = stop_requested(stop) => {
            log_signal(signal);
            Ok(())
        }
    }
}

/// The signal that asks the bar to stop; pending forever when the signal thread is gone.
async fn stop_requested(stop: oneshot::Receiver<StopSignal>) -> StopSignal {
    match stop.await {
        Ok(signal) => signal,
        Err(_) => std::future::pending().await,
    }
}

/// Loads the configuration, builds the core, which starts the stats recorder into `recorder`, and
/// runs the application loop. The scripts and the notification service save in `store`.
fn boot<'a>(
    app_env: &'a Arc<AppEnvironment>,
    recorder: &'a mut Option<RecorderHandle>,
    store: Arc<FileStore>,
) -> BootFuture<'a> {
    Box::pin(async move {
        // 1. Initial configuration and Core Hub
        let (config_adapter, hub) = load_config(app_env)?;

        // Take the instance name before touching Wayland, so a second bar on the same name
        // fails here, and starts serving once the application is built.
        let control_endpoint = control::claim_instance(app_env)?;
        crate::app::crash::prune_crash_reports(&app_env.state_dir());

        // 2. Initialize Wayland and Core App
        let shelf = PictureShelf::default();
        let (wayland_adapter, mut app, reload) =
            build_core((&hub, &shelf, Arc::clone(&store)), app_env, recorder)?;

        // The socket is served before anything yields to the runtime, so a module whose first
        // render never returns still leaves the stats answered, by the thread that serves it.
        let (channels, _control_thread) =
            control::serve(control_endpoint, (app.stats_source(), Arc::clone(&hub)))?;
        app.set_control(channels);
        app.set_store(Arc::<FileStore>::clone(&store));

        // 3. Secondary adapters and the supervisor.
        let bus = wire_secondary(&mut app, &hub, app_env).await;

        // Started by the configuration alone, on a thread of its own, and stopped with `boot`.
        let notifications = notifications::of_session(&hub, shelf, store);

        let _config_watcher = config_adapter.watch(hub.config_tx())?;
        let _file_watchers = start_file_watchers(app_env, reload)?;

        // 5. Start the Core App Orchestrator
        log_started();
        tokio::select! {
            outcome = app.run(wayland_adapter, bus) => outcome?,
            never = notifications.follow() => match never {},
        }

        Ok(())
    })
}

/// Initializes the secondary adapters, and wires the supervisor into `app` for later on-demand
/// starts triggered by a lazily-spawned module. It reads its `[metrics]` settings from the hub,
/// which still holds the initial configuration: the config watcher starts after.
async fn wire_secondary(
    app: &mut BarApp,
    hub: &Arc<SignalHub>,
    app_env: &Arc<AppEnvironment>,
) -> crate::app::state::BusAdapters<cranky_systray::adapters::SniAdapter> {
    let (bus, adapter_supervisor) =
        init_secondary_adapters(hub, app_env, &app.active_signals()).await;
    app.set_adapter_supervisor(adapter_supervisor);
    bus
}

/// Logs that the bar is up, at info level under the `cranky::app::bootstrap` target.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_started() {
    info!("Cranky started successfully.");
}

/// Logs the signal that stops the bar, at info level under the `cranky::app::bootstrap` target.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_signal(signal: StopSignal) {
    info!("Received {}, stopping.", signal.name());
}

/// Logs the last line of the bar, at info level under the `cranky::app::bootstrap` target.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_stopped() {
    info!("Cranky stopped.");
}

/// Logs the boot failure `outcome` holds, if any, with its causes, so `cranky.log` keeps it when
/// stderr goes nowhere, as under `exec-once`.
fn log_boot_failure(outcome: &Result<(), BootError>) {
    if let Err(error) = outcome {
        log_failure_report(&error.report());
    }
}

/// Logs `report`, the text of a boot failure, at error level under the `cranky::app::bootstrap`
/// target.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_failure_report(report: &str) {
    error!("Cranky failed: {report}");
}

/// The line, if any, that follows the report of a failed [`run`] on stderr: a dry remark for a
/// person at a terminal, unless the configuration turns remarks off.
#[must_use]
pub fn failure_aside() -> String {
    Cli::from_process().aside(&FAILED)
}

/// Prints what `inspect` reports to stdout; no runtime, no tracing, no Wayland.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment or the command line cannot be read or stdout
/// cannot be written; a closed pipe, as in `cranky module list | head`, is not an error.
fn run_inspect(cli: &Cli, inspect: Inspect) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let output = cli.inspect(env_adapter.read_environment()?, inspect)?;
    print_output(&output)
}

/// Ejects builtins into the config directory and prints the files written; no runtime, no
/// tracing, no Wayland.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment cannot be read, a name is unknown, a file exists
/// without `--force`, or a file cannot be written.
fn run_eject(cli: &Cli, eject: &Eject) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let output = cli.eject(env_adapter.read_environment()?, eject)?;
    print_output(&output)
}

/// Migrates `[root]` of the config file to `[bar.main]`: the text on stdout, the notes and the
/// paths written on stderr; no runtime, no tracing, no Wayland.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment cannot be read, the config cannot be read or
/// migrated, or a write fails; nothing is changed then.
fn run_migrate(cli: &Cli, migrate: Migrate) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let outcome = cli.migrate(env_adapter.read_environment()?, migrate)?;
    print_output(outcome.stdout())?;
    print_notes(&outcome.stderr())?;
    print_notes(&cli.aside(outcome.remarks()))
}

/// Checks the setup and prints what is wrong, or `ok`; no runtime, no tracing, no Wayland.
///
/// # Errors
///
/// Returns a [`BootError`] when the environment or the command line cannot be read, stdout cannot
/// be written, or [`BootError::Check`] when the setup has problems.
fn run_check(cli: &Cli, format: Format) -> Result<(), BootError> {
    let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
    let report = cli.check(env_adapter.read_environment()?)?;
    print_output(&report.render(format))?;
    check_result(&report)?;
    print_notes(&cli.aside(&VALID))
}

/// `Ok` for a valid setup, [`BootError::Check`] for one with problems, which is what makes the
/// process exit with 1.
const fn check_result(report: &Report) -> Result<(), BootError> {
    match report.problem_count() {
        0 => Ok(()),
        problems => Err(BootError::Check { problems }),
    }
}

/// Writes `output` to stdout; a closed pipe is not an error.
fn print_output(output: &str) -> Result<(), BootError> {
    match std::io::stdout().lock().write_all(output.as_bytes()) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => {
            Err(BootError::Output(error))
        }
        _ => Ok(()),
    }
}

/// Writes `notes` to stderr; a closed pipe is not an error.
fn print_notes(notes: &str) -> Result<(), BootError> {
    match std::io::stderr().lock().write_all(notes.as_bytes()) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => {
            Err(BootError::Output(error))
        }
        _ => Ok(()),
    }
}

/// The single-threaded Tokio runtime, with every driver enabled, the bar runs on.
///
/// # Errors
///
/// Returns [`BootError::Runtime`] when the runtime cannot be built.
fn build_runtime() -> Result<tokio::runtime::Runtime, BootError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(BootError::Runtime)
}

/// Runs `future` to completion on `runtime`, then shuts the runtime down without waiting for its
/// blocking workers: dropping it would wait for ones that never finish, and a bar that failed
/// would hang instead of exiting, out of reach of a supervisor restarting it on failure.
fn block_on_then_detach<T>(runtime: tokio::runtime::Runtime, future: impl Future<Output = T>) -> T {
    let output = runtime.block_on(future);
    runtime.shutdown_background();
    output
}

/// The configuration adapter, with fonts checked by cosmic-text, and a hub holding the
/// initial configuration it loads.
///
/// # Errors
///
/// Returns a [`BootError`] when the initial configuration cannot be loaded.
fn load_config(
    app_env: &Arc<AppEnvironment>,
) -> Result<(ConfigAdapter<CosmicFontValidatorAdapter>, Arc<SignalHub>), BootError> {
    let font_validator = CosmicFontValidatorAdapter::new();
    let config_adapter = ConfigAdapter::new(font_validator, app_env);
    let initial_config = config_adapter.load_initial()?;
    crate::app::crash::follow_wording(initial_config.wording().remarks());

    let hub = Arc::new(SignalHub::new(initial_config));
    Ok((config_adapter, hub))
}

/// Opens the boot channels and builds over `hub` the Wayland adapter, then the module
/// registry and the application, which loads and spawns the modules, and starts the stats
/// recorder into `recorder`; what the file watchers tell of a change comes back.
///
/// # Errors
///
/// Returns a [`BootError`] when Wayland cannot be reached or the application cannot load its
/// modules.
fn build_core(
    (hub, shelf, store): (&Arc<SignalHub>, &PictureShelf, Arc<FileStore>),
    app_env: &Arc<AppEnvironment>,
    recorder: &mut Option<RecorderHandle>,
) -> Result<(WaylandAdapter, BarApp, ReloadTargets), BootError> {
    let channels = BootChannels::new();
    let (wayland_adapter, surface_manager) =
        WaylandAdapter::new(hub.clone(), channels.display_tx().clone(), app_env.clone())?;
    let wayland_adapter = wayland_adapter.with_ui_commands(channels.ui_tx().clone());
    let images = LoadingImageStore::new(Arc::new(SystemFetcher::new(cranky_assets::image_dirs(
        app_env,
    ))))
    .with_shelf(shelf.clone());
    let (deps, state_channels, system_tx) = channels.into_app_parts(hub, Arc::new(surface_manager));
    let stats = Arc::clone(deps.handles().stats());
    let registry = Box::new(
        crate::app::registry::ModuleRegistry::new(app_env.clone())
            .with_images(Arc::new(images.clone()))
            .with_font_validator(CosmicFontValidatorAdapter::new())
            .with_stats(Arc::clone(&stats))
            .with_store(store),
    );
    // The app starts from the configuration the hub holds, the initial one: it must be built
    // before the config watcher starts.
    let app = CrankyApp::new(deps, state_channels, registry)?;
    *recorder = Some(stats_recorder::spawn(
        stats,
        Arc::clone(app_env),
        hub.config_rx(),
    ));
    Ok((wayland_adapter, app, ReloadTargets::new(system_tx, images)))
}

/// Logs that the style directories could not be watched, under the `cranky::app::bootstrap`
/// target too.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_style_watch_failed(error: &StylingError) {
    error!("Failed to watch style directories: {error}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes `toml` as the user configuration file of `home`.
    fn write_config(home: &cranky_test_utils::TestHome, toml: &str) {
        let dir = home.config_dir().as_path().clone();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.toml"), toml).unwrap();
    }

    #[test]
    fn test_the_hub_starts_from_the_user_configuration() {
        let home = cranky_test_utils::TestHome::new("bootstrap");
        write_config(&home, "[metrics]\nupdate_interval_ms = 2500\n");

        let (_config_adapter, hub) = load_config(&home.env()).unwrap();

        let config = hub.config_rx().borrow().clone();
        assert_eq!(config.metrics().update_interval_ms().value(), 2500);
    }

    #[test]
    fn test_an_unreadable_configuration_stops_the_boot() {
        let home = cranky_test_utils::TestHome::new("bootstrap");
        write_config(&home, "this is = = not toml");

        let error = load_config(&home.env()).err().unwrap();

        assert!(matches!(error, BootError::Config(_)), "{error:?}");
    }

    #[test]
    fn test_a_setup_with_problems_fails_the_check_and_a_valid_one_passes() {
        let home = cranky_test_utils::TestHome::new("bootstrap-check");
        let cli = |args: &[&str]| {
            Cli::try_parse_from(std::iter::once("cranky").chain(args.iter().copied())).unwrap()
        };
        let valid = cli(&[]).check(home.fresh_env()).unwrap();
        let missing = home.path().join("nowhere.toml");
        let broken = cli(&["--config", missing.to_str().unwrap()])
            .check(home.fresh_env())
            .unwrap();

        assert!(check_result(&valid).is_ok());
        assert!(matches!(
            check_result(&broken),
            Err(BootError::Check { problems: 1 })
        ));
    }

    /// Starts a blocking task that ends only when `blocked` is released.
    async fn start_blocked(blocked: std::sync::mpsc::Receiver<()>) {
        tokio::runtime::Handle::current().spawn_blocking(move || blocked.recv());
        tokio::task::yield_now().await;
    }

    #[test]
    fn test_the_runtime_ends_without_waiting_for_a_blocking_task_that_never_ends() {
        let runtime = build_runtime().unwrap();
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        let (done_tx, done) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            block_on_then_detach(runtime, start_blocked(blocked));
            done_tx.send(()).unwrap();
        });

        let returned = done.recv_timeout(std::time::Duration::from_secs(5));

        release.send(()).unwrap();
        assert!(
            returned.is_ok(),
            "block_on_then_detach waited for the blocking task"
        );
    }

    #[test]
    fn test_a_stop_ends_a_bar_that_would_never_end_with_success() {
        let (stop_tx, stop_rx) = oneshot::channel();
        stop_tx.send(StopSignal::Term).unwrap();

        let outcome = cranky_test_utils::block_on(until_stopped(
            std::future::pending::<Result<(), BootError>>(),
            stop_rx,
        ));

        assert!(outcome.is_ok());
    }

    #[test]
    fn test_a_signal_thread_that_went_away_is_not_a_stop() {
        let (stop_tx, stop_rx) = oneshot::channel();
        drop(stop_tx);

        let outcome = cranky_test_utils::block_on(until_stopped(
            std::future::ready(Err(BootError::Signals(std::io::Error::other("boot ended")))),
            stop_rx,
        ));

        assert!(matches!(outcome, Err(BootError::Signals(_))));
    }

    #[test]
    fn test_the_runtime_is_single_threaded_with_every_driver() {
        let runtime = build_runtime().unwrap();

        assert_eq!(
            runtime.handle().runtime_flavor(),
            tokio::runtime::RuntimeFlavor::CurrentThread
        );
        runtime.block_on(async {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        });
    }
}
