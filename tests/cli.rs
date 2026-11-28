//! The command line of the `cranky` binary, run as a process: the options and variables that
//! choose the configuration file, before anything reaches Wayland.
//!
//! A config file that does not exist stops the boot at the configuration, so these cases need no
//! compositor and the message names the path that won.

use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Runs `cranky` with `args` and the `CRANKY_*` variables in `variables`, in a throwaway
/// `HOME` of its own that is removed afterwards.
fn cranky(args: &[&str], variables: &[(&str, &str)]) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let home =
        std::env::temp_dir().join(format!("cranky-cli-test-{}-{sequence}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cranky"))
        .args(args)
        .env_clear()
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    output
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn test_the_flag_wins_over_the_variable() {
    let output = cranky(
        &["--config", "/nonexistent/flag.toml"],
        &[("CRANKY_CONFIG", "/nonexistent/variable.toml")],
    );

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("/nonexistent/flag.toml"),
        "{}",
        stderr(&output)
    );
    assert!(
        !stderr(&output).contains("variable.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_the_variable_wins_over_the_xdg_location() {
    let output = cranky(&[], &[("CRANKY_CONFIG", "/nonexistent/variable.toml")]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("/nonexistent/variable.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_the_flag_is_valid_after_the_command() {
    let output = cranky(&["run", "--config", "/nonexistent/flag.toml"], &[]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("/nonexistent/flag.toml"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_an_explicit_file_that_does_not_exist_is_an_error_not_the_default_config() {
    let output = cranky(&["--config", "/nonexistent/config.toml"], &[]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        !stderr(&output).contains("DisplayServer"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_an_empty_variable_falls_through_to_the_xdg_location() {
    // The XDG file is missing too, so the bundled default loads and the boot reaches Wayland.
    let output = cranky(&[], &[("CRANKY_CONFIG", "")]);

    assert!(
        stderr(&output).contains("DisplayServer"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_a_relative_flag_is_made_absolute() {
    let output = cranky(&["--config", "relative/config.toml"], &[]);

    let message = stderr(&output);
    let expected: PathBuf = std::env::current_dir()
        .unwrap()
        .join("relative/config.toml");
    assert!(message.contains(expected.to_str().unwrap()), "{message}");
}

#[test]
fn test_an_invalid_instance_is_a_usage_error() {
    let output = cranky(&["--instance", "a/b"], &[]);

    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("--instance"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_version_and_help_succeed() {
    for flag in ["--version", "--help"] {
        let output = cranky(&[flag], &[]);
        assert_eq!(output.status.code(), Some(0), "{flag}");
        assert!(!output.stdout.is_empty(), "{flag}");
    }
}

#[test]
fn test_an_invalid_instance_variable_is_a_usage_error() {
    let output = cranky(&[], &[("CRANKY_INSTANCE", "a/b")]);

    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("--instance"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_a_valid_instance_variable_is_accepted() {
    // Parsing passes, so the boot goes on to Wayland, which is not there.
    let output = cranky(&[], &[("CRANKY_INSTANCE", "dev")]);

    assert!(
        stderr(&output).contains("DisplayServer"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_the_instance_flag_wins_over_the_variable() {
    let output = cranky(&["--instance", "dev"], &[("CRANKY_INSTANCE", "a/b")]);

    assert!(
        stderr(&output).contains("DisplayServer"),
        "{}",
        stderr(&output)
    );
}
