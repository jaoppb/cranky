//! What a node does when clicked, scrolled or hovered, and the UI commands those actions send to the app.
use cranky_events::core::PointerButton;
use cranky_primitives::geometry::Position;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// What a script asked to happen when a node is clicked or hovered, as built with `ui.action`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub enum UiAction {
    /// Runs the string as a shell command with `sh -c`.
    Exec(String),
    /// Asks a tray item to perform an action.
    SystrayAction {
        /// The tray item to act on.
        id: cranky_events::state::systray::SystrayId,
        /// Which `StatusNotifierItem` method, or fallback chain, to invoke on it.
        action: cranky_events::state::systray::SystrayActionName,
        /// Ignored when dispatched: the pointer position of the event is sent instead.
        #[serde(default)]
        pos: Option<Position>,
    },
    /// Asks the open tray menu to do something, as `ui.action.systray_menu` builds it.
    SystrayMenu(cranky_events::state::systray::MenuRequest),
    /// Calls the named function in the module's own script, with the values bound to it and then
    /// the monitor name as its arguments.
    ScriptCall(super::script_call::ScriptCall),
    /// Shows, hides or toggles a bar, as `ui.action.bar` builds it.
    Bar(BarCommand),
    /// Sends a dispatcher to Hyprland's command socket, as `ui.action.hyprland` builds it.
    Hyprland(cranky_events::state::workspaces::HyprlandDispatch),
    /// Asks a media player to play, pause, change track, seek or set the volume, as
    /// `ui.action.mpris` builds it.
    Mpris(cranky_events::state::mpris::MprisControl),
    /// Asks the notification service to act on its list, as `ui.action.notifications` builds it.
    Notifications(cranky_events::state::notifications::NotificationRequest),
}

/// What a script does to a bar: show it, hide it, or flip it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BarVerb {
    /// Maps the bar.
    Show,
    /// Unmaps the bar.
    Hide,
    /// Shows every targeted bar if any is hidden, otherwise hides them all.
    Toggle,
}

/// The outputs a script's bar command acts on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub enum BarMonitors {
    /// Every output.
    All,
    /// The outputs with these names.
    Named(Vec<String>),
    /// The focused output, for a command that has no click to take an output from.
    Focused,
}

/// A request to show, hide or toggle the bar called `name`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct BarCommand {
    verb: BarVerb,
    name: String,
    /// `None` acts on the output the click happened on.
    #[serde(default)]
    monitors: Option<BarMonitors>,
}

impl BarCommand {
    /// The command applying `verb` to the bar `name` on `monitors`.
    #[must_use]
    pub const fn new(verb: BarVerb, name: String, monitors: Option<BarMonitors>) -> Self {
        Self {
            verb,
            name,
            monitors,
        }
    }

    /// What the command does to the bar.
    #[must_use]
    pub const fn verb(&self) -> BarVerb {
        self.verb
    }

    /// The name of the bar.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The outputs it acts on; `None` is the output of the click.
    #[must_use]
    pub const fn monitors(&self) -> Option<&BarMonitors> {
        self.monitors.as_ref()
    }

    /// This command acting on `monitors` when it named none.
    #[must_use]
    pub fn or_monitors(self, monitors: BarMonitors) -> Self {
        let chosen = self.monitors.unwrap_or(monitors);
        Self {
            monitors: Some(chosen),
            ..self
        }
    }
}

/// What a click on a tray item, an `exec` action or a dismissal key asks the app loop to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiCommand {
    /// Runs a shell command.
    Exec(String),
    /// Sends a dispatcher to Hyprland.
    Hyprland(cranky_events::state::workspaces::HyprlandDispatch),
    /// Sends a control to a media player.
    Mpris(cranky_events::state::mpris::MprisControl),
    /// Asks the notification service to act on its list.
    Notifications(cranky_events::state::notifications::NotificationRequest),
    /// Performs an action on a tray item.
    SystrayAction {
        /// The item the action is for.
        id: cranky_events::state::systray::SystrayId,
        /// What to do with the item.
        action: cranky_events::state::systray::SystrayActionName,
        /// Where the pointer was, when the action needs it.
        pos: Option<Position>,
        /// The output of the click.
        monitor: cranky_primitives::MonitorId,
    },
    /// Asks something of the open tray menu.
    SystrayMenu(cranky_events::state::systray::MenuRequest),
    /// Hides the bar at the site, as `cranky bar hide` does: a key the bar's `dismiss` lists asked
    /// for it.
    HideBar(cranky_events::signals::BarSite),
    /// A module asked to show, hide or toggle a bar, with every output it acts on named.
    Bar {
        /// What to do, to which bar and where.
        command: BarCommand,
        /// The module that asked, which a failure is reported on.
        origin: cranky_primitives::ModuleId,
    },
}

/// Where a module sends the commands the app loop runs for it.
pub trait UiCommandSender: Send + Sync {
    /// Sends `cmd` to the app loop.
    fn send_ui_command(&self, cmd: UiCommand);
}

impl<F> UiCommandSender for F
where
    F: Fn(UiCommand) + Send + Sync,
{
    fn send_ui_command(&self, cmd: UiCommand) {
        self(cmd);
    }
}

impl UiCommandSender for tokio::sync::mpsc::Sender<UiCommand> {
    fn send_ui_command(&self, cmd: UiCommand) {
        if let Err(error) = self.try_send(cmd) {
            log_tokio_send_failed(&error);
        }
    }
}

/// Logs a command the tokio channel refused (full or closed).
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_tokio_send_failed(error: &tokio::sync::mpsc::error::TrySendError<UiCommand>) {
    tracing::error!(?error, "failed to send ui command via tokio channel");
}

impl UiCommandSender for std::sync::mpsc::Sender<UiCommand> {
    fn send_ui_command(&self, cmd: UiCommand) {
        if let Err(error) = self.send(cmd) {
            log_std_send_failed(&error);
        }
    }
}

/// Logs a command the std channel refused because its receiver is gone.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_std_send_failed(error: &std::sync::mpsc::SendError<UiCommand>) {
    tracing::error!(?error, "failed to send ui command via std channel");
}

/// The action bound to each pointer button on a node, and the one a scroll runs; a single action from a script binds left,
/// middle and right alike.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClickHandlers {
    handlers: HashMap<PointerButton, UiAction>,
    scroll: Option<UiAction>,
}

impl ClickHandlers {
    /// No button has an action.
    #[must_use]
    pub fn new() -> Self {
        Self {
            handlers: HashMap::new(),
            scroll: None,
        }
    }

    /// The handlers of a node that only reacts to the primary button with `action`.
    #[must_use]
    pub fn from_single(action: UiAction) -> Self {
        let mut handlers = HashMap::new();
        handlers.insert(PointerButton::Left, action.clone());
        handlers.insert(PointerButton::Middle, action.clone());
        handlers.insert(PointerButton::Right, action);
        Self {
            handlers,
            scroll: None,
        }
    }

    /// Whether any button has an action; a scroll action alone does not count.
    #[must_use]
    pub fn takes_clicks(&self) -> bool {
        !self.handlers.is_empty()
    }

    /// These handlers also running `action` on a scroll, replacing a previous one.
    #[must_use]
    pub fn with_scroll(mut self, action: UiAction) -> Self {
        self.scroll = Some(action);
        self
    }

    /// The action a scroll runs, if any.
    #[must_use]
    pub const fn scroll(&self) -> Option<&UiAction> {
        self.scroll.as_ref()
    }

    /// The action bound to `button`, if any.
    #[must_use]
    pub fn get(&self, button: PointerButton) -> Option<&UiAction> {
        self.handlers.get(&button)
    }

    /// Binds `action` to `button`, replacing a previous binding.
    pub fn insert(&mut self, button: PointerButton, action: UiAction) {
        self.handlers.insert(button, action);
    }

    /// Whether no button has an action.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.handlers.is_empty()
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ClickHandlersHelper {
    Single(UiAction),
    Map(HashMap<String, UiAction>),
}

impl<'de> Deserialize<'de> for ClickHandlers {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        match ClickHandlersHelper::deserialize(deserializer)? {
            ClickHandlersHelper::Single(action) => Ok(Self::from_single(action)),
            ClickHandlersHelper::Map(map) => {
                let handlers = map
                    .into_iter()
                    .filter_map(|(name, action)| Some((PointerButton::from_name(&name)?, action)))
                    .collect();
                Ok(Self {
                    handlers,
                    scroll: None,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_test_utils::capture_logs;

    /// The `Exec` action running `command`.
    fn exec_action(command: &str) -> UiAction {
        UiAction::Exec(command.to_string())
    }

    #[test]
    fn test_click_handlers_operations() {
        let mut handlers = ClickHandlers::new();
        assert!(handlers.is_empty());
        assert_eq!(handlers.get(PointerButton::Left), None);

        handlers.insert(PointerButton::Left, exec_action("left_cmd"));
        assert!(!handlers.is_empty());
        let left = handlers.get(PointerButton::Left);
        assert_eq!(left, Some(&exec_action("left_cmd")));
        assert_eq!(handlers.get(PointerButton::Right), None);

        let single = ClickHandlers::from_single(exec_action("single_cmd"));
        let buttons = [
            PointerButton::Left,
            PointerButton::Middle,
            PointerButton::Right,
        ];
        let bound = buttons.map(|button| single.get(button));
        let cmd = exec_action("single_cmd");
        assert_eq!(bound, [Some(&cmd), Some(&cmd), Some(&cmd)]);
        assert_eq!(single.get(PointerButton::Side), None);
    }

    #[test]
    fn test_click_handlers_carry_a_scroll_action_apart_from_the_buttons() {
        let handlers = ClickHandlers::new();
        assert_eq!(handlers.scroll(), None);
        let scrolling = handlers.with_scroll(exec_action("scroll_cmd"));
        assert_eq!(scrolling.scroll(), Some(&exec_action("scroll_cmd")));
        assert_eq!(scrolling.get(PointerButton::Left), None);
        let single = ClickHandlers::from_single(exec_action("click"));
        assert_eq!(single.scroll(), None);
    }

    #[test]
    fn test_click_handlers_deserialization() {
        let single_json = r#"{"Exec": "single_cmd"}"#;
        let single_handlers: ClickHandlers = serde_json::from_str(single_json).unwrap();
        let single =
            [PointerButton::Left, PointerButton::Right].map(|button| single_handlers.get(button));
        let cmd = exec_action("single_cmd");
        assert_eq!(single, [Some(&cmd), Some(&cmd)]);

        let map_json = r#"{
            "left": {"Exec": "left_cmd"},
            "right": {"Exec": "right_cmd"},
            "middle": {"Exec": "mid_cmd"},
            "side": {"Exec": "side_cmd"},
            "276": {"Exec": "extra_cmd"}
        }"#;
        let map_handlers: ClickHandlers = serde_json::from_str(map_json).unwrap();
        let buttons = [
            PointerButton::Left,
            PointerButton::Right,
            PointerButton::Middle,
            PointerButton::Side,
            PointerButton::Extra,
        ];
        let bound = buttons.map(|button| map_handlers.get(button).cloned());
        let commands = ["left_cmd", "right_cmd", "mid_cmd", "side_cmd", "extra_cmd"];
        assert_eq!(bound, commands.map(|command| Some(exec_action(command))));
    }

    /// The `Exec` command for `command`, as a sender would receive it.
    fn exec(command: &str) -> UiCommand {
        UiCommand::Exec(command.to_string())
    }

    #[test]
    fn test_bar_command_takes_the_default_monitors_only_when_it_names_none() {
        let bare = BarCommand::new(BarVerb::Toggle, "quick".into(), None);
        let focused = bare.clone().or_monitors(BarMonitors::Focused);
        assert_eq!(focused.monitors(), Some(&BarMonitors::Focused));
        let named = BarCommand::new(BarVerb::Show, "quick".into(), Some(BarMonitors::All));
        let kept = named.or_monitors(BarMonitors::Focused);
        assert_eq!(kept.monitors(), Some(&BarMonitors::All));
        assert_eq!((bare.verb(), bare.name()), (BarVerb::Toggle, "quick"));
    }

    #[test]
    fn test_bar_action_deserializes_from_a_script_table() {
        let json = r#"{"Bar": {"verb": "hide", "name": "q", "monitors": {"Named": ["DP-1"]}}}"#;
        let action: UiAction = serde_json::from_str(json).unwrap();
        let expected = BarCommand::new(
            BarVerb::Hide,
            "q".into(),
            Some(BarMonitors::Named(vec!["DP-1".into()])),
        );
        assert_eq!(action, UiAction::Bar(expected));
        let bare: UiAction =
            serde_json::from_str(r#"{"Bar": {"verb": "show", "name": "q"}}"#).unwrap();
        assert_eq!(
            bare,
            UiAction::Bar(BarCommand::new(BarVerb::Show, "q".into(), None))
        );
    }

    #[test]
    fn test_closure_sender_forwards_the_command() {
        let received = std::sync::Mutex::new(Vec::new());
        let sender = |cmd: UiCommand| received.lock().unwrap().push(cmd);
        sender.send_ui_command(exec("run"));
        assert_eq!(received.into_inner().unwrap(), vec![exec("run")]);
    }

    #[test]
    fn test_tokio_sender_delivers_without_logging() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let logs = capture_logs(|| tx.send_ui_command(exec("run")));
        assert_eq!(rx.try_recv().ok(), Some(exec("run")));
        assert_eq!(logs, "");
    }

    #[test]
    fn test_tokio_sender_logs_and_drops_the_command_when_the_channel_is_full() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        tx.send_ui_command(exec("first"));
        let logs = capture_logs(|| tx.send_ui_command(exec("second")));
        assert_eq!(
            logs,
            "ERROR cranky_render::vdom::domain::action: failed to send ui command via tokio \
             channel error=\"Full(..)\"\n"
        );
        assert_eq!(rx.try_recv().ok(), Some(exec("first")));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn test_std_sender_delivers_without_logging() {
        let (tx, rx) = std::sync::mpsc::channel();
        let logs = capture_logs(|| tx.send_ui_command(exec("run")));
        assert_eq!(rx.try_recv().ok(), Some(exec("run")));
        assert_eq!(logs, "");
    }

    #[test]
    fn test_std_sender_logs_when_the_receiver_is_gone() {
        let (tx, rx) = std::sync::mpsc::channel();
        drop(rx);
        let logs = capture_logs(|| tx.send_ui_command(exec("run")));
        assert_eq!(
            logs,
            "ERROR cranky_render::vdom::domain::action: failed to send ui command via std \
             channel error=SendError { .. }\n"
        );
    }

    #[test]
    fn test_click_handlers_deserialization_drops_unknown_button_names() {
        let json = r#"{"left": {"Exec": "left_cmd"}, "wheel": {"Exec": "wheel_cmd"}}"#;
        let handlers: ClickHandlers = serde_json::from_str(json).unwrap();
        let mut expected = ClickHandlers::new();
        expected.insert(PointerButton::Left, UiAction::Exec("left_cmd".into()));
        assert_eq!(handlers, expected);
    }
}
