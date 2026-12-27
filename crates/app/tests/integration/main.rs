//! Integration tests for the D-Bus and Wayland adapters (#35) and for the full app (#244).
//!
//! The adapters find their servers only through the process environment, so
//! this binary never runs a case in the environment it was started in. The
//! parent starts a private `dbus-daemon` and a headless `sway`, then runs this
//! same binary again, once per case, with the environment pointing at them;
//! a child refuses to run anywhere else. The developer's session bus and
//! compositor are never contacted.
//!
//! What a case can use, besides the adapters:
//!
//! - [`app`]: the real `cranky` binary, run on the sandbox's compositor with a configuration the
//!   case writes (a root module that is a Lua script of its own). Waiting for its first frame is a
//!   bounded poll of `grim` screenshots until the module's colour is on screen, never a sleep.
//!   [`app::RunningApp::stop_cleanly`] sends SIGTERM and fails unless the bar exits with status 0,
//!   and [`app::RunningApp::logged_on_disk`] reads the log file the bar flushed on its way out.
//! - [`input`]: a virtual pointer and keyboard. The sandbox has no input device, so its seat has
//!   neither, and `swaymsg` and `wtype` cannot reach a client through it; these devices must exist
//!   before the clients that are to receive input connect.
//! - [`client`]: a second window that takes keyboard focus, so the bar loses it, and records the
//!   keys it receives.
//!
//! There is no Hyprland in the sandbox, so the workspace module has no data and `focused` rules
//! cannot be driven here; both stay unit-tested with fakes.

pub mod app;
pub mod args;
pub mod audio;
pub mod battery;
pub mod brightness;
pub mod cases;
pub mod client;
pub mod dbus;
pub mod full;
pub mod input;
pub mod mpris;
pub mod notifications;
pub mod sandbox;
pub mod support;
pub mod systray;
pub mod wayland;

use std::process::ExitCode;

/// Set by the parent, to the name of the case to run, on each child it
/// starts inside the sandbox.
const CHILD_CASE: &str = "CRANKY_INTEGRATION_CASE";

fn main() -> ExitCode {
    let outcome = std::env::var(CHILD_CASE).map_or_else(
        |_| {
            args::Selection::parse(std::env::args().skip(1))
                .and_then(|selection| cases::run_selected(&selection))
        },
        |name| cases::run_one(&name),
    );
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            support::complain(format_args!("integration: {failure}"));
            ExitCode::FAILURE
        }
    }
}
