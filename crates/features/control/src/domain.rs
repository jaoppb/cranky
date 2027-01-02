//! The commands a client can send, the replies it gets back, and their wire encoding.
//!
//! The wire encoding is protocol version 1: one JSON object per line. A request is
//! `{"v":1,"cmd":"module.reload","args":{"name":"clock"}}`, the reply is `{"ok":true}` or
//! `{"ok":false,"error":{"code":"...","message":"..."}}`.
pub use crate::error_reply::{ErrorCode, ErrorReply};
use crate::instances::Answer;
pub use crate::store_clear::{ClearReport, ClearTarget};
use cranky_events::state::notification_command::{ActionOrder, ActionTarget, NotificationCommand};
use cranky_events::state::notifications::{DoNotDisturb, Invocation};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::oneshot;

/// A command for the running bar; each is a command line verb of `cranky`.
///
/// A name that is `None` means everything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlCommand {
    /// `cranky module reload [<name>]`.
    ModuleReload(Option<String>),
    /// `cranky style reload [<name>]`.
    StyleReload(Option<String>),
    /// `cranky module instances`; answered with the instances the bar runs.
    ModuleInstances,
    /// `cranky module stats [<name>]`; answered with the counters of the modules called `name`,
    /// or of every module when there is none.
    ModuleStats(Option<String>),
    /// `cranky surface hide|show|toggle [<name>...] [--monitor <output>]...`.
    Surface(BarVerb, BarSelector),
    /// `cranky bar ...`, the deprecated spelling of [`ControlCommand::Surface`], which keeps its
    /// own wire names so that a bar started before the upgrade still understands it.
    Bar(BarVerb, BarSelector),
    /// `cranky notifications ...`; answered by the notification service.
    Notifications(NotificationCommand),
    /// `cranky store clear`; answered with what was cleared.
    StoreClear(ClearTarget),
}

/// What a `cranky surface` command does to the surfaces it selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarVerb {
    /// Unmaps the selected bars.
    Hide,
    /// Maps the selected bars.
    Show,
    /// Shows every selected bar if any is hidden, otherwise hides them all.
    Toggle,
}

impl BarVerb {
    /// The verb as the command line and the wire spell it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hide => "hide",
            Self::Show => "show",
            Self::Toggle => "toggle",
        }
    }
}

/// The surfaces and outputs a `cranky surface` command targets.
///
/// No name means the bars configured to be shown; no output means every output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BarSelector {
    names: Vec<String>,
    monitors: Vec<String>,
}

impl BarSelector {
    /// A selector of the bars `names` on the outputs `monitors`.
    #[must_use]
    pub const fn new(names: Vec<String>, monitors: Vec<String>) -> Self {
        Self { names, monitors }
    }

    /// The bar names; empty when none was given.
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// The output names; empty when none was given.
    #[must_use]
    pub fn monitors(&self) -> &[String] {
        &self.monitors
    }
}

impl ControlCommand {
    /// The `cmd` of the wire request: `<noun>.<verb>`, as the command line spells it.
    #[must_use]
    pub const fn wire_name(&self) -> &'static str {
        match self {
            Self::ModuleReload(_) => "module.reload",
            Self::StyleReload(_) => "style.reload",
            Self::ModuleInstances => "module.instances",
            Self::ModuleStats(_) => "module.stats",
            Self::Surface(BarVerb::Hide, _) => "surface.hide",
            Self::Surface(BarVerb::Show, _) => "surface.show",
            Self::Surface(BarVerb::Toggle, _) => "surface.toggle",
            Self::Bar(BarVerb::Hide, _) => "bar.hide",
            Self::Bar(BarVerb::Show, _) => "bar.show",
            Self::Bar(BarVerb::Toggle, _) => "bar.toggle",
            Self::Notifications(command) => notification_wire_name(command),
            Self::StoreClear(_) => STORE_CLEAR,
        }
    }

    /// The command that goes by the wire name `cmd`, with the target `name` and the bar
    /// `selector` from the request's arguments; `None` when `cmd` is not a command this version
    /// knows.
    #[must_use]
    pub fn from_wire(cmd: &str, name: Option<String>, selector: BarSelector) -> Option<Self> {
        match cmd {
            "surface.hide" => Some(Self::Surface(BarVerb::Hide, selector)),
            "surface.show" => Some(Self::Surface(BarVerb::Show, selector)),
            "surface.toggle" => Some(Self::Surface(BarVerb::Toggle, selector)),
            "bar.hide" => Some(Self::Bar(BarVerb::Hide, selector)),
            "bar.show" => Some(Self::Bar(BarVerb::Show, selector)),
            "bar.toggle" => Some(Self::Bar(BarVerb::Toggle, selector)),
            "module.reload" => Some(Self::ModuleReload(name)),
            "style.reload" => Some(Self::StyleReload(name)),
            "module.instances" => Some(Self::ModuleInstances),
            "module.stats" => Some(Self::ModuleStats(name)),
            _ => None,
        }
    }

    /// The target the command names, if it names one.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::ModuleReload(name) | Self::StyleReload(name) | Self::ModuleStats(name) => {
                name.as_deref()
            }
            Self::ModuleInstances
            | Self::Surface(..)
            | Self::Bar(..)
            | Self::Notifications(_)
            | Self::StoreClear(_) => None,
        }
    }
}

/// The wire name of the command that runs an action.
const STORE_CLEAR: &str = "store.clear";
const INVOKE: &str = "notifications.invoke";

/// The wire name of a notification command.
const fn notification_wire_name(command: &NotificationCommand) -> &'static str {
    match command {
        NotificationCommand::SetDnd(DoNotDisturb::Active) => "notifications.dnd_on",
        NotificationCommand::SetDnd(DoNotDisturb::Inactive) => "notifications.dnd_off",
        NotificationCommand::ToggleDnd => "notifications.dnd_toggle",
        NotificationCommand::DndStatus => "notifications.dnd_status",
        NotificationCommand::Dismiss(_) => "notifications.dismiss",
        NotificationCommand::Clear => "notifications.clear",
        NotificationCommand::List => "notifications.list",
        NotificationCommand::Invoke(_) => INVOKE,
    }
}

/// The notification command that goes by the wire name `cmd`, dismissing `id` when it is one.
fn notification_of(cmd: &str, id: Option<u32>) -> Option<NotificationCommand> {
    [
        NotificationCommand::SetDnd(DoNotDisturb::Active),
        NotificationCommand::SetDnd(DoNotDisturb::Inactive),
        NotificationCommand::ToggleDnd,
        NotificationCommand::DndStatus,
        NotificationCommand::Dismiss(id),
        NotificationCommand::Clear,
        NotificationCommand::List,
    ]
    .into_iter()
    .find(|command| notification_wire_name(command) == cmd)
}

/// The order to run the action the arguments `id` and `key` name; a key alone names nothing.
fn invoke_of(id: Option<u32>, key: Option<String>) -> Result<NotificationCommand, ErrorReply> {
    let target = match (id, key) {
        (None, None) => ActionTarget::Newest,
        (Some(id), None) => ActionTarget::Default(id),
        (Some(id), Some(key)) => ActionTarget::Named(Invocation::new(id, key)),
        (None, Some(_)) => {
            return Err(ErrorReply::new(
                ErrorCode::BadRequest,
                "a key needs the id of its notification",
            ));
        }
    };
    Ok(NotificationCommand::Invoke(ActionOrder::new(target)))
}

/// The arguments of `order`: the id and the key that were given.
fn invoke_args(order: &ActionOrder) -> Value {
    let mut args = serde_json::Map::new();
    if let Some(id) = order.id() {
        args.insert("id".to_owned(), json!(id));
    }
    if let Some(key) = order.key() {
        args.insert("key".to_owned(), json!(key));
    }
    Value::Object(args)
}

/// A command received on the socket, with where the bar answers it.
///
/// The bar validates the command against what it has loaded, answers through `reply`, and only
/// then carries it out, so a client is never kept waiting for the work itself.
#[derive(Debug)]
pub struct ControlRequest {
    command: ControlCommand,
    reply: oneshot::Sender<Reply>,
}

impl ControlRequest {
    /// A request for `command`, answered through `reply`.
    #[must_use]
    pub const fn new(command: ControlCommand, reply: oneshot::Sender<Reply>) -> Self {
        Self { command, reply }
    }

    /// Splits the request into the command and the sender of its answer.
    #[must_use]
    pub fn into_parts(self) -> (ControlCommand, oneshot::Sender<Reply>) {
        (self.command, self.reply)
    }
}

/// What the bar answers a command: `Ok` once it validated and queued the command (with the data
/// a query asked for), or the error.
pub type Reply = Result<Answer, ErrorReply>;

/// The protocol version this build speaks.
const VERSION: u64 = 1;

/// The longest line, newline included, either side reads; it bounds what a stray client can make
/// the bar buffer.
pub const MAX_LINE_BYTES: usize = 64 * 1024;

/// The longest line of the reply that carries the notification list.
///
/// A client reads that much for that command only. The store holds 50 entries whose text is cut, and escaping at most
/// doubles it, which stays well under this.
pub const MAX_LIST_REPLY_BYTES: usize = 2 * 1024 * 1024;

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
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    monitors: Vec<String>,
    id: Option<u32>,
    key: Option<String>,
    scope: Option<String>,
}

/// The request line for `command`, newline included.
#[must_use]
pub fn encode_request(command: &ControlCommand) -> String {
    format!("{}\n", request_value(command))
}

/// The JSON object of the request for `command`.
pub(crate) fn request_value(command: &ControlCommand) -> Value {
    let args = match command {
        ControlCommand::Surface(_, selector) | ControlCommand::Bar(_, selector) => {
            bar_args(selector)
        }
        ControlCommand::Notifications(NotificationCommand::Dismiss(Some(id))) => {
            json!({ "id": id })
        }
        ControlCommand::Notifications(NotificationCommand::Invoke(order)) => invoke_args(order),
        ControlCommand::StoreClear(target) => target.args(),
        _ => command
            .name()
            .map_or_else(|| json!({}), |name| json!({ "name": name })),
    };
    json!({ "v": VERSION, "cmd": command.wire_name(), "args": args })
}

/// The arguments of a bar command: the lists the selector holds, left out when empty.
fn bar_args(selector: &BarSelector) -> Value {
    let mut args = serde_json::Map::new();
    if !selector.names().is_empty() {
        args.insert("names".to_owned(), json!(selector.names()));
    }
    if !selector.monitors().is_empty() {
        args.insert("monitors".to_owned(), json!(selector.monitors()));
    }
    Value::Object(args)
}

/// The command a request line carries.
///
/// # Errors
///
/// Returns the error reply to send: `bad_request` for text that is not a request,
/// `unsupported_version` for another version and `unknown_command` for a command this version
/// lacks.
pub fn decode_request(line: &[u8]) -> Result<ControlCommand, ErrorReply> {
    command_of(parse_line(line)?)
}

/// The JSON value of a request line, once its version is known to be right.
pub(crate) fn parse_line(line: &[u8]) -> Result<Value, ErrorReply> {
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
    Ok(value)
}

/// The command a request `value` of the right version carries.
pub(crate) fn command_of(value: Value) -> Result<ControlCommand, ErrorReply> {
    let request = RawRequest::deserialize(value)
        .map_err(|error| ErrorReply::new(ErrorCode::BadRequest, format!("bad request: {error}")))?;
    if request.cmd == INVOKE {
        let invoke = invoke_of(request.args.id, request.args.key)?;
        return Ok(ControlCommand::Notifications(invoke));
    }
    if request.cmd == STORE_CLEAR {
        let scope = request.args.scope.as_deref();
        return ClearTarget::from_args(request.args.names, scope).map(ControlCommand::StoreClear);
    }
    let selector = BarSelector::new(request.args.names, request.args.monitors);
    let notification = notification_of(&request.cmd, request.args.id);
    let command = notification.map(ControlCommand::Notifications);
    let command =
        command.or_else(|| ControlCommand::from_wire(&request.cmd, request.args.name, selector));
    command.ok_or_else(|| {
        ErrorReply::new(
            ErrorCode::UnknownCommand,
            format!("unknown command {:?}", request.cmd),
        )
    })
}

/// The reply line for `reply`, newline included.
#[must_use]
pub fn encode_reply(reply: &Reply) -> String {
    format!("{}\n", reply_value(reply))
}

/// The JSON object of `reply`.
pub(crate) fn reply_value(reply: &Reply) -> Value {
    match reply {
        Ok(answer) => answer.data().map_or_else(
            || json!({ "ok": true }),
            |data| json!({ "ok": true, "data": data }),
        ),
        Err(error) => json!({
            "ok": false,
            "error": { "code": error.code(), "message": error.message() },
        }),
    }
}

/// The reply a line carries; `None` when the line is not a reply.
#[must_use]
pub fn decode_reply(line: &[u8]) -> Option<Reply> {
    let value: Value = serde_json::from_slice(line).ok()?;
    if value.get("ok")?.as_bool()? {
        return Answer::from_data(value.get("data")).map(Ok);
    }
    let error = value.get("error")?;
    let code = error.get("code")?.as_str()?;
    let message = error.get("message").and_then(Value::as_str).unwrap_or("");
    Some(Err(ErrorReply::from_wire(code, message)))
}

#[cfg(test)]
mod command_tests {
    use super::*;

    #[test]
    fn test_a_wire_name_maps_back_to_its_command() {
        let command = ControlCommand::StyleReload(Some("bar".to_string()));
        let parsed = ControlCommand::from_wire(
            command.wire_name(),
            Some("bar".to_string()),
            BarSelector::default(),
        );
        assert_eq!(parsed, Some(command));
        assert_eq!(
            ControlCommand::from_wire("module.reload", None, BarSelector::default()),
            Some(ControlCommand::ModuleReload(None))
        );
    }

    #[test]
    fn test_an_unknown_wire_name_is_no_command() {
        assert_eq!(
            ControlCommand::from_wire("drawer.hide", None, BarSelector::default()),
            None
        );
    }

    #[test]
    fn test_name_is_the_target_of_either_command() {
        assert_eq!(ControlCommand::ModuleReload(None).name(), None);
        assert_eq!(
            ControlCommand::StyleReload(Some("bar".to_string())).name(),
            Some("bar")
        );
    }
}

#[cfg(test)]
mod wire_tests {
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
        assert_eq!(code_of(r#"{"v":1,"cmd":"drawer.hide"}"#), "unknown_command");
    }

    #[test]
    fn test_replies_round_trip() {
        let accepted: Reply = Ok(Answer::Done);
        assert_eq!(encode_reply(&accepted), "{\"ok\":true}\n");
        assert_eq!(decode_reply(b"{\"ok\":true}"), Some(accepted));

        let error: Reply = Err(ErrorReply::new(ErrorCode::UnknownModule, "no module \"x\""));
        let line = encode_reply(&error);
        assert_eq!(decode_reply(line.as_bytes()), Some(error));
    }

    #[test]
    fn test_a_reply_carries_the_instances_a_query_asked_for() {
        use crate::instances::{ModuleInstance, ModuleRole};
        let answer = Answer::Instances(vec![
            ModuleInstance::new("main", "clock", ModuleRole::Placed)
                .rendered_on(vec!["DP-1".to_owned()]),
        ]);
        let reply: Reply = Ok(answer);

        let line = encode_reply(&reply);

        assert!(line.contains("\"data\""), "{line}");
        assert_eq!(decode_reply(line.as_bytes()), Some(reply));
    }

    #[test]
    fn test_a_reply_with_malformed_data_is_not_a_reply() {
        assert_eq!(decode_reply(br#"{"ok":true,"data":{"instances":3}}"#), None);
    }

    #[test]
    fn test_the_instances_command_goes_by_its_wire_name_and_takes_no_name() {
        assert_eq!(
            decode_request(&encode_request(&ControlCommand::ModuleInstances).into_bytes()[..]),
            Ok(ControlCommand::ModuleInstances)
        );
        assert_eq!(
            ControlCommand::ModuleInstances.wire_name(),
            "module.instances"
        );
        assert_eq!(ControlCommand::ModuleInstances.name(), None);
    }

    #[test]
    fn test_a_reply_with_a_code_from_a_newer_bar_is_kept() {
        let line = br#"{"ok":false,"error":{"code":"unknown_gadget","message":"no gadget"}}"#;
        let reply = decode_reply(line).unwrap().unwrap_err();
        assert_eq!(reply.code(), "unknown_gadget");
        assert_eq!(reply.message(), "no gadget");
    }

    #[test]
    fn test_the_bar_error_codes_go_by_their_wire_names() {
        for (code, wire) in [
            (ErrorCode::UnknownBar, "unknown_bar"),
            (ErrorCode::UnknownMonitor, "unknown_monitor"),
        ] {
            let reply: Reply = Err(ErrorReply::new(code, "nothing"));
            let line = encode_reply(&reply);
            assert!(line.contains(wire), "{line}");
            assert_eq!(decode_reply(line.as_bytes()), Some(reply));
        }
    }

    fn selector(names: &[&str], monitors: &[&str]) -> BarSelector {
        let owned = |list: &[&str]| list.iter().map(|item| (*item).to_owned()).collect();
        BarSelector::new(owned(names), owned(monitors))
    }

    #[test]
    fn test_a_bar_request_round_trips_with_every_verb_and_selector() {
        let selectors = [
            selector(&[], &[]),
            selector(&["drawer"], &[]),
            selector(&[], &["DP-1", "HDMI-A-1"]),
            selector(&["main", "drawer"], &["DP-1"]),
        ];
        let verbs = [BarVerb::Hide, BarVerb::Show, BarVerb::Toggle];
        let commands = verbs.iter().flat_map(|verb| {
            selectors
                .iter()
                .map(|chosen| ControlCommand::Bar(*verb, chosen.clone()))
        });
        for command in commands {
            let line = encode_request(&command);
            assert_eq!(decode_request(line.trim_end().as_bytes()), Ok(command));
        }
    }

    #[test]
    fn test_a_bar_request_has_the_documented_shape() {
        let command = ControlCommand::Bar(BarVerb::Toggle, selector(&["drawer"], &["DP-1"]));
        let value: Value = serde_json::from_str(&encode_request(&command)).unwrap();
        assert_eq!(
            value,
            json!({"v": 1, "cmd": "bar.toggle", "args": {"names": ["drawer"], "monitors": ["DP-1"]}})
        );
        let bare = ControlCommand::Bar(BarVerb::Hide, BarSelector::default());
        let value: Value = serde_json::from_str(&encode_request(&bare)).unwrap();
        assert_eq!(value, json!({"v": 1, "cmd": "bar.hide", "args": {}}));
    }

    #[test]
    fn test_a_bar_request_without_args_selects_nothing_in_particular() {
        assert_eq!(
            decode_request(br#"{"v":1,"cmd":"bar.show"}"#),
            Ok(ControlCommand::Bar(BarVerb::Show, BarSelector::default()))
        );
        assert_eq!(
            code_of(r#"{"v":1,"cmd":"bar.show","args":{"names":"main"}}"#),
            "bad_request"
        );
    }

    #[test]
    fn test_surface_and_bar_go_by_their_own_wire_names() {
        let chosen = selector(&["drawer"], &["DP-1"]);
        let cases = [
            (
                ControlCommand::Surface(BarVerb::Hide, chosen.clone()),
                "surface.hide",
            ),
            (
                ControlCommand::Surface(BarVerb::Show, chosen.clone()),
                "surface.show",
            ),
            (
                ControlCommand::Surface(BarVerb::Toggle, chosen.clone()),
                "surface.toggle",
            ),
            (ControlCommand::Bar(BarVerb::Hide, chosen), "bar.hide"),
        ];
        for (command, name) in cases {
            assert_eq!(command.wire_name(), name);
            let line = encode_request(&command);
            assert_eq!(decode_request(line.trim_end().as_bytes()), Ok(command));
        }
    }

    #[test]
    fn test_every_notification_command_round_trips_and_its_answers_too() {
        let commands = [
            NotificationCommand::SetDnd(DoNotDisturb::Active),
            NotificationCommand::SetDnd(DoNotDisturb::Inactive),
            NotificationCommand::ToggleDnd,
            NotificationCommand::DndStatus,
            NotificationCommand::Dismiss(None),
            NotificationCommand::Dismiss(Some(u32::MAX)),
            NotificationCommand::Clear,
            NotificationCommand::List,
        ];
        for command in commands.map(ControlCommand::Notifications) {
            let line = encode_request(&command);
            assert_eq!(decode_request(line.trim_end().as_bytes()), Ok(command));
        }
        for dnd in [DoNotDisturb::Active, DoNotDisturb::Inactive] {
            let reply: Reply = Ok(Answer::Dnd(dnd));
            assert_eq!(decode_reply(encode_reply(&reply).as_bytes()), Some(reply));
        }
        let bad = br#"{"v":1,"cmd":"notifications.dismiss","args":{"id":-1}}"#;
        assert_eq!(decode_request(bad).unwrap_err().code(), "bad_request");
    }

    #[test]
    fn test_an_action_to_run_round_trips_with_what_was_given() {
        let targets = [
            ActionTarget::Newest,
            ActionTarget::Default(7),
            ActionTarget::Named(Invocation::new(7, "zebrakey".to_owned())),
        ];
        for target in targets {
            let order = ActionOrder::new(target);
            let command = ControlCommand::Notifications(NotificationCommand::Invoke(order));
            let line = encode_request(&command);
            assert!(!format!("{command:?}").contains("zebrakey"));
            assert_eq!(decode_request(line.trim_end().as_bytes()), Ok(command));
        }
    }

    #[test]
    fn test_a_key_with_no_id_is_a_bad_request_that_does_not_name_it() {
        let line = br#"{"v":1,"cmd":"notifications.invoke","args":{"key":"zebrakey"}}"#;
        let refused = decode_request(line).unwrap_err();
        assert_eq!(refused.code(), "bad_request");
        assert!(!refused.message().contains("zebrakey"), "{refused:?}");
    }

    #[test]
    fn test_garbage_is_not_a_reply() {
        assert_eq!(decode_reply(b"hello"), None);
        assert_eq!(decode_reply(br#"{"ok":false}"#), None);
        assert_eq!(decode_reply(br#"{"nope":1}"#), None);
    }
}

#[cfg(test)]
mod stats_command_tests {
    use super::*;

    #[test]
    fn test_the_stats_command_round_trips_with_and_without_a_name() {
        for command in [
            ControlCommand::ModuleStats(None),
            ControlCommand::ModuleStats(Some("clock".to_owned())),
        ] {
            let line = encode_request(&command);
            assert_eq!(decode_request(line.trim_end().as_bytes()), Ok(command));
        }
    }

    #[test]
    fn test_the_stats_command_has_the_documented_wire_shape() {
        let command = ControlCommand::ModuleStats(Some("clock".to_owned()));
        let value: Value = serde_json::from_str(&encode_request(&command)).unwrap();
        assert_eq!(
            value,
            json!({"v": 1, "cmd": "module.stats", "args": {"name": "clock"}})
        );
        assert_eq!(command.wire_name(), "module.stats");
        assert_eq!(command.name(), Some("clock"));
        assert_eq!(ControlCommand::ModuleStats(None).name(), None);
    }

    #[test]
    fn test_the_too_large_error_goes_by_its_wire_name() {
        let reply: Reply = Err(ErrorReply::new(ErrorCode::ReplyTooLarge, "too big"));
        let line = encode_reply(&reply);
        assert!(line.contains("\"reply_too_large\""), "{line}");
        assert_eq!(decode_reply(line.as_bytes()), Some(reply));
    }
}
