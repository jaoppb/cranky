//! The `cranky` binary: runs the bar, or sends a command to a running one.

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    match cranky::app::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "Error: {}", error.report());
            error.exit_code()
        }
    }
}
