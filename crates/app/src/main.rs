//! The `cranky` binary: runs the bar, or sends a command to a running one.

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    match cranky::app::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let mut stderr = std::io::stderr();
            let _ = writeln!(stderr, "Error: {}", error.report());
            let _ = stderr.write_all(cranky::app::failure_aside().as_bytes());
            error.exit_code()
        }
    }
}
