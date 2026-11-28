//! Protocol version 1: one JSON object per line.
//!
//! A request is `{"v":1,"cmd":"module.reload","args":{"name":"clock"}}`, the reply is
//! `{"ok":true}` or `{"ok":false,"error":{"code":"...","message":"..."}}`.

use super::{ControlCommand, ErrorCode, ErrorReply, Reply};
use serde::Deserialize;
use serde_json::{Value, json};

/// The protocol version this build speaks.
const VERSION: u64 = 1;

/// The longest line, newline included, either side reads; it bounds what a stray client can make
/// the bar buffer.
pub const MAX_LINE_BYTES: usize = 64 * 1024;

/// The fields of a request once its version is known to be right.
#[derive(Deserialize)]
struct RawRequest {
    cmd: String,
    #[serde(default)]
    args: RawArgs,
}

/// The arguments this version reads; others are ignored, so a later optional argument does not
/// break an older bar.
#[derive(Deserialize, Default)]
struct RawArgs {
    name: Option<String>,
}

/// The request line for `command`, newline included.
#[must_use]
pub fn encode_request(command: &ControlCommand) -> String {
    let args = command
        .name()
        .map_or_else(|| json!({}), |name| json!({ "name": name }));
    let request = json!({ "v": VERSION, "cmd": command.wire_name(), "args": args });
    format!("{request}\n")
}

/// The command a request line carries.
///
/// # Errors
///
/// Returns the error reply to send: `bad_request` for text that is not a request,
/// `unsupported_version` for another version and `unknown_command` for a command this version
/// lacks.
pub fn decode_request(line: &[u8]) -> Result<ControlCommand, ErrorReply> {
    let value: Value = serde_json::from_slice(line)
        .map_err(|error| ErrorReply::new(ErrorCode::BadRequest, format!("not JSON: {error}")))?;
    let version = value.get("v").and_then(Value::as_u64).ok_or_else(|| {
        ErrorReply::new(ErrorCode::BadRequest, "the request has no integer \"v\"")
    })?;
    if version != VERSION {
        return Err(ErrorReply::new(
            ErrorCode::UnsupportedVersion,
            format!("this instance speaks version {VERSION}, not {version}"),
        ));
    }
    let request = RawRequest::deserialize(value)
        .map_err(|error| ErrorReply::new(ErrorCode::BadRequest, format!("bad request: {error}")))?;
    ControlCommand::from_wire(&request.cmd, request.args.name).ok_or_else(|| {
        ErrorReply::new(
            ErrorCode::UnknownCommand,
            format!("unknown command {:?}", request.cmd),
        )
    })
}

/// The reply line for `reply`, newline included.
#[must_use]
pub fn encode_reply(reply: &Reply) -> String {
    let value = match reply {
        Ok(()) => json!({ "ok": true }),
        Err(error) => json!({
            "ok": false,
            "error": { "code": error.code(), "message": error.message() },
        }),
    };
    format!("{value}\n")
}

/// The reply a line carries; `None` when the line is not a reply.
#[must_use]
pub fn decode_reply(line: &[u8]) -> Option<Reply> {
    let value: Value = serde_json::from_slice(line).ok()?;
    if value.get("ok")?.as_bool()? {
        return Some(Ok(()));
    }
    let error = value.get("error")?;
    let code = error.get("code")?.as_str()?;
    let message = error.get("message").and_then(Value::as_str).unwrap_or("");
    Some(Err(ErrorReply::from_wire(code, message)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code_of(line: &str) -> String {
        decode_request(line.as_bytes())
            .unwrap_err()
            .code()
            .to_string()
    }

    #[test]
    fn test_a_request_round_trips_with_and_without_a_name() {
        for command in [
            ControlCommand::ModuleReload(None),
            ControlCommand::ModuleReload(Some("clock".to_string())),
            ControlCommand::StyleReload(None),
            ControlCommand::StyleReload(Some("base".to_string())),
        ] {
            let line = encode_request(&command);
            assert!(line.ends_with('\n'));
            assert_eq!(decode_request(line.trim_end().as_bytes()), Ok(command));
        }
    }

    #[test]
    fn test_the_request_has_the_documented_shape() {
        let line = encode_request(&ControlCommand::ModuleReload(Some("clock".to_string())));
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            value,
            json!({"v": 1, "cmd": "module.reload", "args": {"name": "clock"}})
        );
    }

    #[test]
    fn test_missing_args_mean_everything_and_unknown_args_are_ignored() {
        assert_eq!(
            decode_request(br#"{"v":1,"cmd":"style.reload"}"#),
            Ok(ControlCommand::StyleReload(None))
        );
        assert_eq!(
            decode_request(br#"{"v":1,"cmd":"style.reload","args":{"monitors":["DP-1"],"x":1}}"#),
            Ok(ControlCommand::StyleReload(None))
        );
    }

    #[test]
    fn test_a_line_that_is_not_a_request_is_bad_request() {
        assert_eq!(code_of("not json"), "bad_request");
        assert_eq!(code_of(r#"{"cmd":"module.reload"}"#), "bad_request");
        assert_eq!(code_of(r#"{"v":"1","cmd":"module.reload"}"#), "bad_request");
        assert_eq!(code_of(r#"{"v":1}"#), "bad_request");
        assert_eq!(
            code_of(r#"{"v":1,"cmd":"module.reload","args":{"name":3}}"#),
            "bad_request"
        );
    }

    #[test]
    fn test_another_version_is_unsupported_even_when_the_rest_differs() {
        assert_eq!(
            code_of(r#"{"v":2,"cmd":"module.reload"}"#),
            "unsupported_version"
        );
        assert_eq!(code_of(r#"{"v":2,"commands":[]}"#), "unsupported_version");
    }

    #[test]
    fn test_a_command_from_a_later_version_is_unknown() {
        assert_eq!(code_of(r#"{"v":1,"cmd":"bar.hide"}"#), "unknown_command");
    }

    #[test]
    fn test_replies_round_trip() {
        let accepted: Reply = Ok(());
        assert_eq!(encode_reply(&accepted), "{\"ok\":true}\n");
        assert_eq!(decode_reply(b"{\"ok\":true}"), Some(accepted));

        let error: Reply = Err(ErrorReply::new(ErrorCode::UnknownModule, "no module \"x\""));
        let line = encode_reply(&error);
        assert_eq!(decode_reply(line.as_bytes()), Some(error));
    }

    #[test]
    fn test_a_reply_with_a_code_from_a_newer_bar_is_kept() {
        let line = br#"{"ok":false,"error":{"code":"unknown_drawer","message":"no drawer"}}"#;
        let reply = decode_reply(line).unwrap().unwrap_err();
        assert_eq!(reply.code(), "unknown_drawer");
        assert_eq!(reply.message(), "no drawer");
    }

    #[test]
    fn test_garbage_is_not_a_reply() {
        assert_eq!(decode_reply(b"hello"), None);
        assert_eq!(decode_reply(br#"{"ok":false}"#), None);
        assert_eq!(decode_reply(br#"{"nope":1}"#), None);
    }
}
