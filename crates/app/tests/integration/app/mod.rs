//! The full app: the real `cranky` binary, run on the sandbox's compositor and bus with a
//! configuration of the test's own.

pub mod config;

use crate::support::{Context, Failure, Outcome, WAIT, complain, ensure, within, within_for};
use crate::wayland::sway::{Rgb, Screenshot};
use config::ConfigDir;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};
use tokio::process::{Child, Command};

/// How long dropping an app sleeps between two looks at whether it has exited.
const REAP: Duration = Duration::from_millis(1);

/// A running `cranky`, killed when dropped, which returns once it has exited. It reads its sockets from the environment of the case,
/// which is the sandbox's, so it cannot reach the developer's session.
#[derive(Debug)]
pub(crate) struct RunningApp {
    process: Child,
    log: PathBuf,
    state: PathBuf,
}

impl RunningApp {
    /// Starts the app on `config`, its output kept in a log for the failures.
    pub(crate) fn start(config: &ConfigDir) -> Outcome<Self> {
        Self::start_with(config, &[])
    }

    /// Starts the app on `config` as [`RunningApp::start`] does, with `envs` added to its
    /// environment.
    pub(crate) fn start_with(config: &ConfigDir, envs: &[(&str, &str)]) -> Outcome<Self> {
        let log = config.home().join("cranky.log");
        let state = config.home().join("state");
        let file = std::fs::File::create(&log).context("create the app log")?;
        let process = Command::new(env!("CARGO_BIN_EXE_cranky"))
            .env("XDG_CONFIG_HOME", config.home())
            .env("XDG_STATE_HOME", &state)
            .envs(envs.iter().copied())
            .stdin(Stdio::null())
            .stdout(file.try_clone().context("share the app log")?)
            .stderr(file)
            .spawn()
            .context("start cranky")?;
        Ok(Self {
            process,
            log,
            state,
        })
    }

    /// The process id, while the app has not been waited for.
    pub(crate) fn pid(&self) -> Option<u32> {
        self.process.id()
    }

    /// Runs `cranky <args>` against this app, as a user's keybind would, and returns its exit
    /// status; it finds the app through the environment of the case, which is the sandbox's.
    pub(crate) async fn command(&self, args: &[&str]) -> Outcome<std::process::ExitStatus> {
        Command::new(env!("CARGO_BIN_EXE_cranky"))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .context("run a cranky command")
    }

    /// Runs `cranky <args>` as [`RunningApp::command`] does and returns everything it ended with:
    /// its status and what it printed on stdout and stderr.
    pub(crate) async fn output(&self, args: &[&str]) -> Outcome<std::process::Output> {
        Command::new(env!("CARGO_BIN_EXE_cranky"))
            .args(args)
            .stdin(Stdio::null())
            .output()
            .await
            .context("run a cranky command and capture its output")
    }

    /// Waits until a screenshot no longer shows the app's bar: it is unmapped.
    pub(crate) async fn until_bar_is_gone(&mut self, colour: Rgb, height: usize) -> Outcome {
        within(
            "the bar to leave the screen",
            self.screenshots_until_gone(colour, height),
        )
        .await?
    }

    async fn screenshots_until_gone(&mut self, colour: Rgb, height: usize) -> Outcome {
        while self.screenshot_shows(colour, height).await? {}
        Ok(())
    }

    /// The process id of the app, `None` once it was waited for.
    pub(crate) fn pid(&self) -> Option<u32> {
        self.process.id()
    }

    /// Fails, with what the app logged, if it has already exited.
    fn ensure_running(&mut self) -> Outcome {
        let status = self.process.try_wait().context("poll the app")?;
        ensure(
            || status.is_none(),
            || format!("cranky exited early ({status:?}):\n{}", self.logged()),
        )
    }

    /// What the app has logged so far, for a case to show when it fails.
    pub(crate) fn logged(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    /// Waits until a screenshot shows the app's bar, `height` pixels tall, in `colour` from edge to
    /// edge: the first frame of its root module is on screen.
    pub(crate) async fn until_bar_shows(&mut self, colour: Rgb, height: usize) -> Outcome {
        within(
            "the app's first frame to be on screen",
            self.screenshots_until(colour, height),
        )
        .await?
    }

    async fn screenshots_until(&mut self, colour: Rgb, height: usize) -> Outcome {
        while !self.screenshot_shows(colour, height).await? {}
        Ok(())
    }

    /// Waits until a screenshot shows the app's bar on the left edge, `thickness` pixels wide, in
    /// `colour`.
    pub(crate) async fn until_side_bar_shows(&mut self, colour: Rgb, thickness: u32) -> Outcome {
        let thickness = usize::try_from(thickness).map_err(|_| Failure::new("thickness"))?;
        self.ensure_running()?;
        while !Screenshot::take()
            .await?
            .shows_side_bar(colour, thickness)?
        {
            self.ensure_running()?;
        }
        Ok(())
    }

    /// Takes one screenshot and reports whether it shows the bar in `colour`.
    async fn screenshot_shows(&mut self, colour: Rgb, height: usize) -> Outcome<bool> {
        self.ensure_running()?;
        Screenshot::take().await?.shows_bar(colour, height)
    }

    /// What the bar wrote to its stats files, `stats-<date>.jsonl` in its state directory, one
    /// line each; empty when there is none.
    pub(crate) fn stats_on_disk(&self) -> Vec<String> {
        let directory = self.state.join("cranky").join("default");
        let Ok(entries) = std::fs::read_dir(directory) else {
            return Vec::new();
        };
        let named = |name: &str| name.starts_with("stats-") && name.contains(".jsonl");
        entries
            .flatten()
            .filter(|entry| named(&entry.file_name().to_string_lossy()))
            .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
            .flat_map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
            .collect()
    }

    /// What the bar wrote to its log file, `cranky.log.<date>` in its state directory, which has
    /// everything only once the log guard flushed it: what proves a clean stop.
    pub(crate) fn logged_on_disk(&self) -> String {
        let directory = self.state.join("cranky").join("default");
        let Ok(entries) = std::fs::read_dir(directory) else {
            return String::new();
        };
        entries
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("cranky.log.")
            })
            .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
            .collect()
    }

    /// Sends the app the signal `name` (`TERM`, `INT`, `HUP`) without waiting for it to go.
    pub(crate) async fn send(&self, name: &str) -> Outcome {
        let pid = self
            .process
            .id()
            .context("the app has no process id")?
            .to_string();
        // `kill` is a shell builtin: no program beyond `sh` is needed.
        let script = format!("kill -{name} \"$0\"");
        let sent = Command::new("sh")
            .args(["-c", &script, &pid])
            .status()
            .await
            .context(&format!("send SIG{name}"))?;
        ensure(|| sent.success(), || format!("kill ended with {sent}"))
    }

    /// Waits up to `deadline` for the app to exit, and returns how it ended.
    pub(crate) async fn exit_within(&mut self, deadline: Duration) -> Outcome<ExitStatus> {
        within_for(deadline, "the app to exit", self.process.wait())
            .await?
            .map_err(|error| Failure::new(format!("wait for the app: {error}")))
    }

    /// Ends the app with SIGTERM and waits for it to go, returning how it ended: the bar stops by
    /// itself on the signal, and its deadline ends it if it does not.
    pub(crate) async fn stop(&mut self) -> Outcome<ExitStatus> {
        self.ensure_running()?;
        self.send("TERM").await?;
        self.exit_within(WAIT).await
    }

    /// Ends the app as [`RunningApp::stop`] does, and fails, with what the app logged, unless it
    /// exited with status 0.
    pub(crate) async fn stop_cleanly(mut self) -> Outcome {
        let status = self.stop().await?;
        ensure(
            || status.success(),
            || format!("cranky did not stop cleanly ({status}):\n{}", self.logged()),
        )
    }
}

/// Kills the app and waits for it to exit: a bar it still had on screen would pass for the bar of
/// the next case, which paints the same colour.
impl Drop for RunningApp {
    fn drop(&mut self) {
        let started = Instant::now();
        let _ = self.process.start_kill();
        while matches!(self.process.try_wait(), Ok(None)) && started.elapsed() < WAIT {
            std::thread::sleep(REAP);
        }
        if matches!(self.process.try_wait(), Ok(None)) {
            complain(format_args!(
                "integration: cranky outlived its kill by {WAIT:?}"
            ));
        }
    }
}
