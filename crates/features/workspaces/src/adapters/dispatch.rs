//! Sends a script's [`HyprlandDispatch`] to Hyprland's command socket, as `hyprctl dispatch` does.
//!
//! Every argument is written as an escaped Lua string literal: no shell runs, and a workspace name
//! cannot break out of Hyprland's Lua.
use super::hyprland::{HyprError, query_socket};
use cranky_events::state::workspaces::HyprlandDispatch;
use std::fmt::Write as _;

/// Asks Hyprland to run `dispatch`, blocking until it answers.
///
/// # Errors
///
/// [`HyprError::NoInstance`] outside a Hyprland session, [`HyprError::InputOutput`] when the
/// socket fails, and [`HyprError::Rejected`] when Hyprland answers anything but `ok`.
pub fn dispatch(
    dispatch: &HyprlandDispatch,
    app_env: &cranky_env::domain::AppEnvironment,
) -> Result<(), HyprError> {
    let reply = query_socket(&request(dispatch), app_env)?;
    check_reply(reply)
}

/// The socket request for `dispatch`; the leading `/` gives it no flags, so a `/` in an argument
/// is never read as one.
fn request(dispatch: &HyprlandDispatch) -> String {
    let expression = match dispatch {
        HyprlandDispatch::ToggleSpecial(name) => {
            format!("hl.dsp.workspace.toggle_special({})", lua_string(name))
        }
        HyprlandDispatch::FocusWorkspace(id) => {
            format!(
                "hl.dsp.focus({{ workspace = {} }})",
                lua_string(&id.to_string())
            )
        }
    };
    format!("/dispatch {expression}")
}

/// `text` as a double-quoted Lua string literal: `\` and `"` escaped, and every ASCII control
/// character written as a `\ddd` decimal escape, so the literal stays on one line.
fn lua_string(text: &str) -> String {
    let mut literal = String::with_capacity(text.len().saturating_add(2));
    literal.push('"');
    for character in text.chars() {
        match character {
            '\\' => literal.push_str("\\\\"),
            '"' => literal.push_str("\\\""),
            control if control.is_ascii_control() => {
                let _ = write!(literal, "\\{:03}", u32::from(control));
            }
            other => literal.push(other),
        }
    }
    literal.push('"');
    literal
}

/// `Ok` when Hyprland's `reply` is `ok`, surrounding whitespace aside.
fn check_reply(reply: String) -> Result<(), HyprError> {
    if reply.trim() == "ok" {
        return Ok(());
    }
    Err(HyprError::Rejected { reply })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;

    #[test]
    fn test_a_name_with_quotes_and_backslashes_stays_one_lua_string() {
        assert_eq!(lua_string(r#"it's "x"\y"#), r#""it's \"x\"\\y""#);
        assert_eq!(lua_string("a\nb\u{0}"), r#""a\010b\000""#);
        assert_eq!(lua_string("mägic/ws"), "\"mägic/ws\"");
    }

    #[test]
    fn test_requests_carry_no_flags_and_the_escaped_argument() {
        let toggle = HyprlandDispatch::ToggleSpecial(r#"it's "x""#.into());
        assert_eq!(
            request(&toggle),
            r#"/dispatch hl.dsp.workspace.toggle_special("it's \"x\"")"#
        );
        let focus = HyprlandDispatch::FocusWorkspace(7);
        assert_eq!(
            request(&focus),
            r#"/dispatch hl.dsp.focus({ workspace = "7" })"#
        );
    }

    #[test]
    fn test_only_an_ok_reply_succeeds() {
        assert!(check_reply("ok".into()).is_ok());
        assert!(check_reply("ok\n".into()).is_ok());
        let error = check_reply("Invalid dispatcher".into()).unwrap_err();
        assert!(
            matches!(&error, HyprError::Rejected { reply } if reply == "Invalid dispatcher"),
            "{error:?}"
        );
    }

    #[test]
    fn test_dispatch_needs_a_hyprland_session() {
        let home = cranky_test_utils::TestHome::new("dispatch-no-instance");
        let error = dispatch(&HyprlandDispatch::FocusWorkspace(1), &home).unwrap_err();
        assert!(matches!(error, HyprError::NoInstance), "{error:?}");
    }

    /// An environment whose Hyprland socket is `.socket.sock` under `runtime/hypr/sig`.
    fn env_with_socket(runtime: &std::path::Path) -> cranky_env::domain::AppEnvironment {
        use cranky_env::domain::{
            AppEnvironment, BaseDirectories, CrankyConfigDir, HyprlandInstanceSignature, RustLog,
            XdgCacheHome, XdgDirs, XdgRuntimeDir,
        };
        AppEnvironment::new(
            BaseDirectories::new(XdgDirs::new(
                XdgCacheHome::new(runtime.to_path_buf()),
                CrankyConfigDir::new(runtime.to_path_buf()),
                XdgRuntimeDir::new(runtime.to_path_buf()),
            )),
            RustLog::new(String::new()),
            Some(HyprlandInstanceSignature::new("sig".into())),
        )
    }

    /// Runs `dispatch` against a fake Hyprland that answers `reply`, and gives back the request it
    /// received with the result.
    fn dispatch_to_fake(
        command: &HyprlandDispatch,
        reply: &str,
    ) -> (String, Result<(), HyprError>) {
        let home = cranky_test_utils::TestHome::new("dispatch-fake");
        let socket_dir = home.path().join("hypr").join("sig");
        std::fs::create_dir_all(&socket_dir).unwrap();
        let listener = UnixListener::bind(socket_dir.join(".socket.sock")).unwrap();
        let reply = reply.to_string();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = [0_u8; 512];
            let read = stream.read(&mut buffer).unwrap();
            stream.write_all(reply.as_bytes()).unwrap();
            String::from_utf8(buffer[..read].to_vec()).unwrap()
        });
        let result = dispatch(command, &env_with_socket(home.path()));
        (server.join().unwrap(), result)
    }

    #[test]
    fn test_dispatch_writes_the_request_and_reads_the_reply() {
        let command = HyprlandDispatch::ToggleSpecial(r#"it's "x""#.into());
        let (received, result) = dispatch_to_fake(&command, "ok");
        assert_eq!(received, request(&command));
        assert!(result.is_ok(), "{result:?}");

        let (_, result) = dispatch_to_fake(&command, "no such workspace");
        assert!(
            matches!(result, Err(HyprError::Rejected { ref reply }) if reply == "no such workspace"),
            "{result:?}"
        );
    }
}
