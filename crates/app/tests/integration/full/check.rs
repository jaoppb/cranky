//! `cranky config check` on the sandbox's compositor: it lists the connected outputs over a
//! connection that asks for nothing else, and says when there is no display to ask.

use crate::app::config::ConfigDir;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq, within};
use crate::wayland::bar::OUTPUT;
use std::process::{Output, Stdio};
use tokio::process::Command;

/// The requests the check may make.
const ASKED: [&str; 3] = ["wl_display@", "wl_registry@", "wl_output@"];

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(check::lists_the_connected_outputs_and_creates_no_surface),
        case!(check::says_the_outputs_were_not_read_without_a_display),
    ]
}

/// A configuration with a content rule for the sandbox's output, so that the outputs matter.
fn ruled_config() -> Outcome<ConfigDir> {
    let config = ConfigDir::create(super::PROBE, super::PROBE_HEIGHT)?;
    config.rewrite(&format!(
        "[bar.main]\nmodule = \"probe\"\n[[bar.main.rule]]\nmonitors = [\"{OUTPUT}\"]\noptions = {{ left = [] }}\n"
    ))?;
    Ok(config)
}

/// `cranky config check` run on `config` with `envs`; `WAYLAND_DISPLAY` is the sandbox's unless
/// `display` removes it.
async fn check_with(config: &ConfigDir, args: &[&str], display: Display) -> Outcome<Output> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cranky"));
    command
        .args(["config", "check"])
        .args(args)
        .env("XDG_CONFIG_HOME", config.home())
        .env("XDG_STATE_HOME", config.home().join("state"))
        .env("WAYLAND_DEBUG", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    if matches!(display, Display::None) {
        command.env_remove("WAYLAND_DISPLAY");
    }
    within("cranky config check to end", command.output())
        .await?
        .context("run cranky config check")
}

enum Display {
    Sandbox,
    None,
}

/// The JSON names the sandbox's output, and every request the check sent is to the display, the
/// registry or an output, so no surface was made.
async fn lists_the_connected_outputs_and_creates_no_surface() -> Outcome {
    let config = ruled_config()?;
    let output = check_with(&config, &["--json"], Display::Sandbox).await?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let traffic = String::from_utf8_lossy(&output.stderr).into_owned();
    ensure_eq("the exit code", &output.status.code(), &Some(0))?;
    ensure(
        || text.contains(&format!("\"outputs\":[\"{OUTPUT}\"]")),
        || format!("the outputs are not listed:\n{text}{traffic}"),
    )?;
    only_asked(&traffic)
}

/// The `WAYLAND_DEBUG` log `traffic` shows at least one request, all of them to [`ASKED`].
fn only_asked(traffic: &str) -> Outcome {
    let requests: Vec<&str> = traffic
        .lines()
        .filter(|line| line.contains(" -> "))
        .collect();
    ensure(
        || requests.iter().any(|line| line.contains("wl_registry@")),
        || format!("no request was logged:\n{traffic}"),
    )?;
    ensure(
        || {
            requests
                .iter()
                .all(|line| ASKED.iter().any(|object| line.contains(object)))
        },
        || format!("the check asked for more than the outputs:\n{traffic}"),
    )
}

/// Without `WAYLAND_DISPLAY` the check still exits 0 and prints the note.
async fn says_the_outputs_were_not_read_without_a_display() -> Outcome {
    let config = ruled_config()?;
    let output = check_with(&config, &[], Display::None).await?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    ensure_eq("the exit code", &output.status.code(), &Some(0))?;
    ensure(
        || text.contains("note: outputs not read (no Wayland display)"),
        || format!("the note is missing:\n{text}"),
    )
}
