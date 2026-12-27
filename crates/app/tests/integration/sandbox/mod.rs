//! The private `dbus-daemon` and headless `sway` the cases run against, and
//! the re-execution of this binary inside them.

pub mod bus;
pub mod pause;
pub mod sway;

use crate::CHILD_CASE;
use crate::support::{Context, Outcome, ensure};
use bus::{Bus, Policy};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use sway::Sway;
use tokio::process::Command;

/// Start of the name of every sandbox runtime directory.
const DIR_PREFIX: &str = "cranky-integration-";

/// Set on each case to the process id of the sandbox's sway.
const SWAY_PID: &str = "CRANKY_INTEGRATION_SWAY_PID";

/// Variables that would lead a process to the developer's own session.
const SESSION_VARIABLES: [&str; 7] = [
    "DISPLAY",
    "HYPRLAND_INSTANCE_SIGNATURE",
    "PULSE_COOKIE",
    "PULSE_SERVER",
    "SWAYSOCK",
    "WAYLAND_DISPLAY",
    "WAYLAND_SOCKET",
];

/// The private bus and compositor, and the directory their sockets live in.
/// Dropping it kills both servers, then removes the directory: fields drop
/// in the order they are declared.
pub(crate) struct Sandbox {
    sway: Sway,
    bus: Bus,
    dir: RuntimeDir,
}

impl Sandbox {
    pub(crate) async fn start() -> Outcome<Self> {
        for program in ["dbus-daemon", "sway", "swaymsg", "grim"] {
            require(program)?;
        }
        let dir = RuntimeDir::create()?;
        let bus = Bus::start(dir.path(), Policy::Open).await?;
        let sway = Sway::start(dir.path(), bus.address()).await?;
        Ok(Self { sway, bus, dir })
    }

    /// Kills both servers and waits for them, which dropping alone does not.
    pub(crate) async fn stop(mut self) {
        self.sway.stop().await;
        self.bus.stop().await;
    }

    /// The system bus address of case `name`: the private bus, except for the case that needs
    /// the system bus unreachable, which gets a socket nobody listens on.
    fn system_bus_address(&self, name: &str) -> String {
        if name == crate::dbus::UNREACHABLE_SYSTEM_BUS_CASE {
            return format!("unix:path={}/no-system-bus", self.dir.path().display());
        }
        self.bus.address().to_string()
    }

    /// The address of the session bus of case `name`: the shared one's, except for the case that
    /// loses its bus, which starts one of its own at a path it can start one at again.
    fn address_for(&self, name: &str) -> String {
        if name == crate::notifications::notify_names::LOST_BUS_CASE {
            let path = self.dir.path().join("lost-bus");
            return format!("{}{}", bus::REUSABLE_PATH_VARIABLE_PREFIX, path.display());
        }
        self.bus.address().to_owned()
    }

    /// The session bus of case `name`: the shared one, except for the case that needs a bus that
    /// refuses the watcher name, which gets a private bus of its own beside it.
    async fn session_bus_for(&self, name: &str) -> Outcome<Option<Bus>> {
        if name != crate::systray::race::DENIED_NAME_CASE {
            return Ok(None);
        }
        let dir = self.dir.path().join("denied");
        std::fs::create_dir(&dir).context("create the denying bus directory")?;
        Bus::start(&dir, Policy::DenyWatcherName).await.map(Some)
    }

    /// Runs this binary again as the case `name`. The child keeps the
    /// parent's environment (so `cargo llvm-cov` still collects its profile)
    /// except for everything that names a session.
    pub(crate) async fn run_case(&self, name: &str) -> Outcome {
        let mut denying = self.session_bus_for(name).await?;
        let session = denying
            .as_ref()
            .map_or_else(|| self.address_for(name), |bus| bus.address().to_owned());
        let outcome = self.run_child(name, &session).await;
        // A case stops sway to order events; one that was killed could not resume it.
        if let Some(pid) = self.sway.pid() {
            pause::signal("CONT", pid)?;
        }
        if let Some(bus) = denying.as_mut() {
            bus.stop().await;
        }
        outcome
    }

    /// What leads a case to the sandbox's sway, which runs as process `pid`.
    fn compositor(&self, pid: u32) -> [(&'static str, String); 3] {
        [
            ("WAYLAND_DISPLAY", self.sway.wayland_display().to_string()),
            ("SWAYSOCK", self.sway.ipc_socket().to_string()),
            (SWAY_PID, pid.to_string()),
        ]
    }

    /// Runs the child process of case `name` on the session bus at `session`.
    async fn run_child(&self, name: &str, session: &str) -> Outcome {
        let binary = std::env::current_exe().context("locate this test binary")?;
        let sway = self.sway.pid().context("sway has exited")?;
        let output = without_session(Command::new(binary))
            .env(CHILD_CASE, name)
            .env("XDG_RUNTIME_DIR", self.dir.path())
            .env("DBUS_SESSION_BUS_ADDRESS", session)
            .env("DBUS_SYSTEM_BUS_ADDRESS", self.system_bus_address(name))
            .envs(self.compositor(sway))
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .context("re-execute this test binary inside the sandbox")?;
        ensure(
            || output.status.success(),
            || {
                format!(
                    "    {}\n    ({})",
                    String::from_utf8_lossy(&output.stderr).trim_end(),
                    output.status
                )
            },
        )
    }
}

/// `command` without the variables that name the developer's session.
fn without_session(mut command: Command) -> Command {
    for variable in SESSION_VARIABLES {
        command.env_remove(variable);
    }
    command
}

/// Child side: refuses to run a case anywhere but inside a sandbox, whatever
/// the environment says, so a stray [`CHILD_CASE`] cannot point the adapters
/// at the developer's own buses or compositor.
pub(crate) fn ensure_inside() -> Outcome {
    let variable = |name: &str| std::env::var(name).unwrap_or_default();
    let dir = variable("XDG_RUNTIME_DIR");
    let session_bus = variable("DBUS_SESSION_BUS_ADDRESS");
    let private_dir = Path::new(&dir)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(DIR_PREFIX));
    let private_buses =
        session_bus.contains(&dir) && variable("DBUS_SYSTEM_BUS_ADDRESS").contains(&dir);
    let display = variable("WAYLAND_DISPLAY");
    let private_display = !display.is_empty() && Path::new(&dir).join(display).exists();
    ensure(
        || private_dir && private_buses && private_display,
        || {
            format!(
                "{CHILD_CASE} is set outside a sandbox (XDG_RUNTIME_DIR={dir:?}); refusing to run"
            )
        },
    )
}

/// A missing program fails the run by name; nothing is ever skipped.
fn require(program: &str) -> Outcome {
    let found = std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()));
    ensure(
        || found,
        || format!("required program `{program}` was not found in PATH"),
    )
}

/// A throwaway `XDG_RUNTIME_DIR`, removed on drop.
struct RuntimeDir(PathBuf);

impl RuntimeDir {
    fn create() -> Outcome<Self> {
        let path = std::env::temp_dir().join(format!("{DIR_PREFIX}{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .context("create the private runtime directory")?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for RuntimeDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
