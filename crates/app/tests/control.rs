//! The control socket of the `cranky` binary, run as a process: the exit codes of the commands
//! that talk to a bar, the guard against a second bar on one name, and a stale socket.
//!
//! No compositor is needed: the bar side is played by a listener of the test, and a real
//! `cranky run` stops at the Wayland connection, after it took the socket.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;

/// A throwaway runtime directory, removed on drop.
struct Runtime(PathBuf);

impl Runtime {
    #[cfg(test)]
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("cranky-ctl-test-{}-{sequence}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// The socket of `instance`.
    fn socket(&self, instance: &str) -> PathBuf {
        self.0.join("cranky").join(format!("{instance}.sock"))
    }

    /// Runs `cranky` with `args` against this runtime directory, with `WAYLAND_DISPLAY` unset.
    #[cfg(test)]
    fn cranky(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_cranky"))
            .args(args)
            .env_clear()
            .env("HOME", &self.0)
            .env("XDG_RUNTIME_DIR", &self.0)
            .env("XDG_CONFIG_HOME", self.0.join("config"))
            .env("XDG_STATE_HOME", self.0.join("state"))
            .output()
            .unwrap()
    }

    /// Runs `cranky` like [`Self::cranky`], inside a session whose display is `display`.
    #[cfg(test)]
    fn cranky_in_session(&self, args: &[&str], display: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_cranky"))
            .args(args)
            .env_clear()
            .env("HOME", &self.0)
            .env("XDG_RUNTIME_DIR", &self.0)
            .env("XDG_CONFIG_HOME", self.0.join("config"))
            .env("XDG_STATE_HOME", self.0.join("state"))
            .env("WAYLAND_DISPLAY", display)
            .output()
            .unwrap()
    }

    /// A listener on the socket of `instance`, in a directory made as the bar makes it.
    #[cfg(test)]
    fn listen(&self, instance: &str) -> UnixListener {
        let directory = self.0.join("cranky");
        std::fs::create_dir_all(&directory).unwrap();
        UnixListener::bind(self.socket(instance)).unwrap()
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[cfg(test)]
/// Plays a bar that reads one request line, answers `reply` and returns what it read.
fn fake_bar(listener: &UnixListener, reply: &'static str) -> JoinHandle<String> {
    let listener = listener.try_clone().unwrap();
    std::thread::spawn(move || {
        let (stream, _address) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        (&stream).write_all(reply.as_bytes()).unwrap();
        line
    })
}

#[test]
fn test_a_reload_with_no_bar_listening_exits_3() {
    let runtime = Runtime::new();

    let output = runtime.cranky(&["module", "reload", "--instance", "dev"]);

    assert_eq!(output.status.code(), Some(3));
    let message = stderr(&output);
    assert!(
        message.contains("no cranky instance is listening"),
        "{message}"
    );
    assert!(message.contains("dev.sock"), "{message}");
}

#[test]
fn test_a_socket_that_refuses_connections_exits_3() {
    let runtime = Runtime::new();
    drop(runtime.listen("dev"));

    let output = runtime.cranky(&["style", "reload", "--instance", "dev"]);

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
}

#[test]
fn test_an_accepted_reload_exits_0_and_prints_nothing() {
    let runtime = Runtime::new();
    let listener = runtime.listen("dev");
    let bar = fake_bar(&listener, "{\"ok\":true}\n");

    let output = runtime.cranky(&["--instance", "dev", "module", "reload", "clock"]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    let request: serde_json::Value = serde_json::from_str(&bar.join().unwrap()).unwrap();
    assert_eq!(
        request,
        serde_json::json!({"v": 1, "cmd": "module.reload", "args": {"name": "clock"}})
    );
}

#[test]
fn test_reloading_everything_sends_no_name() {
    let runtime = Runtime::new();
    let listener = runtime.listen("dev");
    let bar = fake_bar(&listener, "{\"ok\":true}\n");

    let output = runtime.cranky(&["style", "reload", "--instance", "dev"]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let request: serde_json::Value = serde_json::from_str(&bar.join().unwrap()).unwrap();
    assert_eq!(
        request,
        serde_json::json!({"v": 1, "cmd": "style.reload", "args": {}})
    );
}

#[test]
fn test_a_refused_command_exits_1_with_the_message() {
    let runtime = Runtime::new();
    let listener = runtime.listen("dev");
    let reply =
        "{\"ok\":false,\"error\":{\"code\":\"unknown_module\",\"message\":\"no module nope\"}}\n";
    let bar = fake_bar(&listener, reply);

    let output = runtime.cranky(&["module", "reload", "nope", "--instance", "dev"]);

    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("no module nope"), "{message}");
    assert!(message.contains("unknown_module"), "{message}");
    bar.join().unwrap();
}

#[test]
fn test_each_client_reaches_only_its_own_instance() {
    let runtime = Runtime::new();
    let one = runtime.listen("one");
    let two = runtime.listen("two");
    let bar_one = fake_bar(&one, "{\"ok\":true}\n");
    let bar_two = fake_bar(&two, "{\"ok\":true}\n");

    let output = runtime.cranky(&["module", "reload", "a", "--instance", "two"]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(bar_two.join().unwrap().contains("\"a\""));
    // The first bar was never contacted: a client for it still gets through afterwards.
    let output = runtime.cranky(&["module", "reload", "b", "--instance", "one"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(bar_one.join().unwrap().contains("\"b\""));
}

#[test]
fn test_a_second_bar_on_a_taken_name_is_refused_with_the_instance_hint() {
    let runtime = Runtime::new();
    let _running = runtime.listen("dev");

    let output = runtime.cranky(&["run", "--instance", "dev"]);

    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("already running"), "{message}");
    assert!(message.contains("--instance"), "{message}");
    assert!(
        runtime.socket("dev").exists(),
        "the running bar keeps its socket"
    );
}

#[test]
fn test_a_stale_socket_does_not_block_the_next_start() {
    let runtime = Runtime::new();
    drop(runtime.listen("dev"));
    assert!(Path::new(&runtime.socket("dev")).exists());

    let output = runtime.cranky(&["--instance", "dev"]);

    // The name was free, so the boot went on to Wayland, which is not there.
    let message = stderr(&output);
    assert!(
        message.contains("Display server connection failed"),
        "{message}"
    );
    assert!(
        !runtime.socket("dev").exists(),
        "a bar that stops frees its socket"
    );
}

#[test]
fn test_the_socket_directory_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let runtime = Runtime::new();

    let output = runtime.cranky(&["--instance", "dev"]);

    assert!(
        stderr(&output).contains("Display server"),
        "{}",
        stderr(&output)
    );
    let mode = std::fs::metadata(runtime.0.join("cranky"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn test_an_unnamed_client_targets_the_default_socket() {
    let runtime = Runtime::new();

    let output = runtime.cranky(&["module", "reload"]);

    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("default.sock"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn test_an_unnamed_client_ignores_the_wayland_display() {
    let runtime = Runtime::new();
    let listener = runtime.listen("default");
    let bar = fake_bar(&listener, "{\"ok\":true}\n");

    let output = runtime.cranky_in_session(&["module", "reload", "a"], "wayland-7");

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(bar.join().unwrap().contains("\"a\""));
}

#[test]
fn test_a_second_unnamed_bar_is_refused_with_the_instance_hint() {
    let runtime = Runtime::new();
    let _running = runtime.listen("default");

    let output = runtime.cranky_in_session(&["run"], "wayland-7");

    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("already running"), "{message}");
    assert!(message.contains("--instance"), "{message}");
    assert!(
        runtime.socket("default").exists(),
        "the running bar keeps its socket"
    );
}

#[test]
fn test_the_dot_names_are_usage_errors() {
    let runtime = Runtime::new();

    for name in [".", ".."] {
        let output = runtime.cranky(&["module", "reload", "--instance", name]);

        assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    }
}

#[test]
fn test_a_reply_that_is_not_a_reply_exits_1() {
    let runtime = Runtime::new();
    let listener = runtime.listen("dev");
    let bar = fake_bar(&listener, "hello\n");

    let output = runtime.cranky(&["module", "reload", "--instance", "dev"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("does not understand"),
        "{}",
        stderr(&output)
    );
    bar.join().unwrap();
}

#[test]
fn test_a_bar_that_hangs_up_without_answering_exits_1() {
    let runtime = Runtime::new();
    let listener = runtime.listen("dev");
    let bar = fake_bar(&listener, "");

    let output = runtime.cranky(&["style", "reload", "--instance", "dev"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("does not understand"),
        "{}",
        stderr(&output)
    );
    bar.join().unwrap();
}

#[test]
fn test_cranky_bar_still_works_and_says_on_stderr_that_it_is_deprecated() {
    let home = Runtime::new();
    for (noun, warned) in [("bar", true), ("surface", false)] {
        let listener = home.listen("default");
        let bar = fake_bar(&listener, "{\"ok\":true}\n");

        let output = home.cranky(&[noun, "toggle", "drawer"]);

        let request = bar.join().unwrap();
        assert!(request.contains(&format!("\"{noun}.toggle\"")), "{request}");
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stdout, b"");
        let written = stderr(&output);
        assert_eq!(written.contains("cranky surface"), warned, "{written}");
        assert_eq!(written.is_empty(), !warned, "{written}");
        std::fs::remove_file(home.socket("default")).unwrap();
    }
}

/// Writes `content` to the saved file `name` of the default instance of `runtime`.
#[cfg(test)]
fn save(runtime: &Runtime, name: &str, content: &str) -> PathBuf {
    let folder = runtime.0.join("state/cranky/dev/data");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    std::fs::write(&path, content).unwrap();
    path
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn test_saved_data_is_listed_and_cleared_with_no_bar_listening() {
    let runtime = Runtime::new();
    let file = save(&runtime, "clock.json", "{}");

    let listed = runtime.cranky(&["--instance", "dev", "store", "list", "--json"]);
    let cleared = runtime.cranky(&["--instance", "dev", "store", "clear", "--all"]);
    let after = runtime.cranky(&["--instance", "dev", "store", "list"]);

    assert_eq!(
        stdout(&listed),
        "{\"files\":[{\"bad\":false,\"bytes\":2,\"owner\":\"clock\"}]}\n"
    );
    assert_eq!(cleared.status.code(), Some(0), "{}", stderr(&cleared));
    assert_eq!(stdout(&cleared), "clock\n");
    assert!(!file.exists());
    assert_eq!(after.status.code(), Some(0), "{}", stderr(&after));
    assert_eq!(stdout(&after), "");
}

#[test]
fn test_a_running_bar_is_asked_to_clear_and_the_file_is_left_to_it() {
    let runtime = Runtime::new();
    let file = save(&runtime, "clock.json", "{}");
    let listener = runtime.listen("dev");
    let bar = fake_bar(
        &listener,
        "{\"ok\":true,\"data\":{\"cleared\":[\"clock\"],\"failed\":[\"volume: cannot delete it\"]}}\n",
    );

    let output = runtime.cranky(&["--instance", "dev", "store", "clear", "clock", "volume"]);

    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert_eq!(stdout(&output), "clock\n");
    assert!(stderr(&output).contains("volume: cannot delete it"));
    assert!(file.exists());
    let request: serde_json::Value = serde_json::from_str(&bar.join().unwrap()).unwrap();
    assert_eq!(
        request,
        serde_json::json!({"v": 1, "cmd": "store.clear", "args": {"names": ["clock", "volume"]}})
    );
}

#[test]
fn test_a_clear_that_names_nothing_is_a_usage_error() {
    let runtime = Runtime::new();

    let output = runtime.cranky(&["store", "clear"]);

    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
}
