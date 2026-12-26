//! Stopping and resuming the sandbox's sway, so a case can have the bar take commands while the
//! compositor's answers are still on their way.

use super::SWAY_PID;
use crate::support::{Context, Outcome, ensure};
use std::path::PathBuf;
use std::process::Command;

/// The sandbox's sway, stopped; dropping it resumes it, so a case that fails or times out leaves
/// it running.
#[derive(Debug)]
pub(crate) struct PausedSway {
    pid: u32,
}

impl PausedSway {
    /// Stops the sway of the sandbox this case runs in, and no other process.
    pub(crate) fn pause() -> Outcome<Self> {
        let pid = sandbox_sway()?;
        signal("STOP", pid)?;
        Ok(Self { pid })
    }
}

impl Drop for PausedSway {
    fn drop(&mut self) {
        let _ = signal("CONT", self.pid);
    }
}

/// Sends the signal `name` to the process `pid`.
pub(super) fn signal(name: &str, pid: u32) -> Outcome {
    // `kill` is a shell builtin: no program beyond `sh` is needed.
    let script = format!("kill -{name} \"$0\"");
    let sent = Command::new("sh")
        .args(["-c", &script, &pid.to_string()])
        .status()
        .context("run kill")?;
    ensure(|| sent.success(), || format!("kill ended with {sent}"))
}

/// The process id the parent gave for its sway, once its command line shows that it runs the
/// config of this sandbox.
fn sandbox_sway() -> Outcome<u32> {
    let pid: u32 = std::env::var(SWAY_PID)
        .context("the sandbox did not name its sway")?
        .parse()
        .context("the sway process id is not a number")?;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
    let config = PathBuf::from(dir).join("sway.conf");
    let command_line =
        std::fs::read(format!("/proc/{pid}/cmdline")).context("read the sway command line")?;
    let ours = command_line
        .split(|byte| *byte == 0)
        .any(|argument| argument == config.as_os_str().as_encoded_bytes());
    ensure(
        || ours,
        || format!("process {pid} is not the sandbox's sway"),
    )?;
    Ok(pid)
}
