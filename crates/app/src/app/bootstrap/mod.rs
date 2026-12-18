//! Composition root: reads the environment, builds every adapter and the
//! application, and drives it until it exits.

mod channels;
mod control;
mod error;
mod secondary;
mod tracing_setup;
mod watchers;

use crate::app::cli::{Cli, Command, Eject, Format, Inspect, Migrate, Report, render_instances};
use crate::app::commands::SystemCommand;
use crate::app::state::CrankyApp;
use channels::BootChannels;
use cranky_canvas::adapters::font::CosmicFontValidatorAdapter;
use cranky_config::adapters::ConfigAdapter;
use cranky_control::domain::ControlCommand;
use cranky_control::instances::Answer;
use cranky_env::domain::AppEnvironment;
use cranky_env::ports::EnvironmentPort;
use cranky_events::signals::SignalHub;
use cranky_images::adapters::{LoadingImageStore, SystemFetcher};
use cranky_module_runtime::ports::LayoutEvent;
use cranky_render::layout_engine::domain::DisplayCommand;
use cranky_render::styling::domain::StylingError;
use cranky_render::vdom::domain::UiCommand;
use cranky_wayland::adapters::wayland::WaylandAdapter;
pub use error::BootError;
use secondary::init_secondary_adapters;
use std::io::Write;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{error, info, info_span};
use tracing_setup::init_tracing;
use watchers::start_file_watchers;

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

/// Runs the bar with the environment the command line `cli` adjusts.
///
/// # Errors
///
/// Returns a [`BootError`] on the failures [`run`] lists.
fn run_bar(cli: &Cli) -> Result<(), BootError> {
    block_on_then_detach(build_runtime()?, async {
        let env_adapter = cranky_env::adapters::OsEnvironmentAdapter;
        let app_env = Arc::new(cli.apply(env_adapter.read_environment()?)?);

        let _guard = init_tracing(&app_env);

        let main_span = info_span!("cranky_main");
        let _main_enter = main_span.enter();

        info!("Starting Cranky bar (Hexagonal + Reactive)...");

        // What fails from here on is logged, so `cranky.log` keeps it when stderr goes nowhere.
        let outcome = async {
            // 1. Initial configuration and Core Hub
            let (config_adapter, hub) = load_config(&app_env)?;

            // Take the instance name before touching Wayland, so a second bar on the same name
            // fails here, and starts serving once the application is built.
            let control_endpoint = control::claim_instance(&app_env)?;

            // 2. Initialize Wayland and Core App
            let (wayland_adapter, mut app, system_tx) = build_core(&hub, &app_env)?;

            // 3. Initialize secondary adapters, and wire the supervisor in for
            // later on-demand starts triggered by a lazily-spawned module. It
            // reads its `[metrics]` settings from the hub, which still holds the
            // initial configuration: the config watcher starts below.
            let (bus, adapter_supervisor) =
                init_secondary_adapters(&hub, &app_env, &app.active_signals()).await;
            app.set_adapter_supervisor(adapter_supervisor);
            app.set_control(control::serve(control_endpoint));

            let _config_watcher = config_adapter.watch(hub.config_tx())?;
            let _file_watchers = start_file_watchers(&app_env, system_tx)?;

            // 5. Start the Core App Orchestrator
            info!("Cranky started successfully.");
            app.run(wayland_adapter, bus).await?;

            Ok(())
        }
        .await;
        log_boot_failure(&outcome);
        outcome
    })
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
    print_notes(&outcome.stderr())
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
    check_result(&report)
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

    let hub = Arc::new(SignalHub::new(initial_config));
    Ok((config_adapter, hub))
}

/// Opens the boot channels and builds over `hub` the Wayland adapter, then the module
/// registry and the application, which loads and spawns the modules; the system channel's
/// sender comes back for the file watchers.
///
/// # Errors
///
/// Returns a [`BootError`] when Wayland cannot be reached or the application cannot load its
/// modules.
fn build_core(
    hub: &Arc<SignalHub>,
    app_env: &Arc<AppEnvironment>,
) -> Result<(WaylandAdapter, BarApp, mpsc::Sender<SystemCommand>), BootError> {
    let channels = BootChannels::new();
    let (wayland_adapter, surface_manager) =
        WaylandAdapter::new(hub.clone(), channels.display_tx().clone(), app_env.clone())?;
    let wayland_adapter = wayland_adapter.with_ui_commands(channels.ui_tx().clone());
    let images = Arc::new(LoadingImageStore::new(Arc::new(SystemFetcher::new())));
    let registry =
        Box::new(crate::app::registry::ModuleRegistry::new(app_env.clone()).with_images(images));
    let (deps, state_channels, system_tx) = channels.into_app_parts(hub, Arc::new(surface_manager));
    // The app starts from the configuration the hub holds, the initial one: it must be built
    // before the config watcher starts.
    let app = CrankyApp::new(deps, state_channels, registry)?;
    Ok((wayland_adapter, app, system_tx))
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
