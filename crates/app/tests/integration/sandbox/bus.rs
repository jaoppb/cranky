//! The private `dbus-daemon`. It prints its address once it listens, so
//! waiting for that line is waiting for the bus.

use crate::support::{Context, Outcome, within};
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

/// What a bus's policy refuses.
#[derive(Clone, Copy)]
pub(crate) enum Policy {
    /// Nothing: every peer owns any name.
    Open,
    /// Owning `org.kde.StatusNotifierWatcher`, which the bus answers with `AccessDenied`.
    DenyWatcherName,
}

impl Policy {
    const fn rules(self) -> &'static str {
        match self {
            Self::Open => "",
            Self::DenyWatcherName => "\n    <deny own=\"org.kde.StatusNotifierWatcher\"/>",
        }
    }
}

/// What starts the address of a bus that listens at a path, so it can be started there again.
pub(crate) const REUSABLE_PATH_VARIABLE_PREFIX: &str = "unix:path=";

pub(crate) struct Bus {
    process: Child,
    address: String,
}

impl Bus {
    pub(crate) async fn start(dir: &Path, policy: Policy) -> Outcome<Self> {
        let listen = format!("unix:dir={}", dir.display());
        Self::listening(&dir.join("bus.conf"), &listen, policy).await
    }

    /// Starts a bus listening at the socket `path`, in a directory that exists.
    pub(crate) async fn start_at(path: &Path, policy: Policy) -> Outcome<Self> {
        let _ = std::fs::remove_file(path);
        let listen = format!("{REUSABLE_PATH_VARIABLE_PREFIX}{}", path.display());
        Self::listening(&path.with_extension("conf"), &listen, policy).await
    }

    async fn listening(config: &Path, listen: &str, policy: Policy) -> Outcome<Self> {
        std::fs::write(config, config_for(listen, policy))
            .context("write the dbus-daemon config")?;
        let mut process = Command::new("dbus-daemon")
            .arg("--nofork")
            .arg("--print-address")
            .arg(format!("--config-file={}", config.display()))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("start dbus-daemon")?;
        let stdout = process
            .stdout
            .take()
            .context("dbus-daemon was started without a stdout pipe")?;
        let address = within("dbus-daemon to print its address", async {
            BufReader::new(stdout).lines().next_line().await
        })
        .await?
        .context("read the dbus-daemon address")?
        .context("dbus-daemon exited before printing its address")?;
        Ok(Self { process, address })
    }

    pub(crate) fn address(&self) -> &str {
        &self.address
    }

    pub(crate) async fn stop(&mut self) {
        let _ = self.process.kill().await;
    }
}

/// A session bus that listens only at `listen`, lets every peer talk to any other and own any
/// name `policy` does not refuse, and knows no service to activate.
fn config_for(listen: &str, policy: Policy) -> String {
    format!(
        r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>{listen}</listen>
  <policy context="default">
    <allow send_destination="*"/>
    <allow receive_sender="*"/>
    <allow own="*"/>{}
  </policy>
</busconfig>
"#,
        policy.rules()
    )
}
