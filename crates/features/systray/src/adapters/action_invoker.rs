//! Routes a click or scroll on a tray item to the D-Bus calls it stands for: the action plan, the
//! calls made on the item with their fallbacks, and the errors reported when every fallback fails.
use super::menu_controller::Session;
use super::menu_session::MenuReadError;
use cranky_events::state::systray::{ItemIsMenu, SystrayActionCall, SystrayItem};
use cranky_primitives::geometry::Position;
use std::fmt;
use std::time::Duration;
use tracing::{debug, error, warn};
use zbus::Proxy;

/// Logs the item call about to be made, out of line to keep its caller under `cognitive_complexity`.
fn log_calling(call: ItemCall) {
    debug!("trigger_action: Calling {call} on D-Bus");
}

/// Logs the primary call about to be made on an item, out of line to keep its caller under `cognitive_complexity`.
fn log_primary_calling(item_is_menu: ItemIsMenu, call: ItemCall) {
    debug!(
        "trigger_action: item_is_menu={}, calling {call} on D-Bus",
        bool::from(item_is_menu)
    );
}

/// Logs that an item call succeeded, out of line to keep its caller under `cognitive_complexity`.
fn log_succeeded(call: ItemCall) {
    debug!("trigger_action: {call} succeeded");
}

/// Logs that an item call failed, out of line to keep its caller under `cognitive_complexity`.
fn log_failed(call: ItemCall, error: &zbus::Error) {
    error!("trigger_action: {call} failed: {error}");
}

/// A call the item rejected, and the error it answered with.
struct FailedCall<'error> {
    /// The rejected call.
    call: ItemCall,
    /// What the item answered.
    error: &'error zbus::Error,
}

/// Logs the fallback call tried after one failed, out of line to keep its caller under `cognitive_complexity`.
fn log_falling_back(failed: &FailedCall<'_>, fallback: ItemCall) {
    let FailedCall { call, error } = failed;
    warn!("trigger_action: {call} failed: {error}, attempting {fallback}");
}

/// Logs that every way of opening the context menu failed, out of line to keep its caller under `cognitive_complexity`.
fn log_context_menu_failed(position: Position, failures: &ContextMenuFailures) {
    let call = ItemCall::ContextMenu(position);
    error!("trigger_action: {call} failed: {failures}");
}

/// Logs an action the invoker does not recognize, out of line to keep its caller under `cognitive_complexity`.
fn log_unrecognized(action: &str) {
    warn!("trigger_action: Unrecognized action '{action}'");
}

/// Logs how `call` ended: a debug line when it succeeded, an error line when it failed.
fn report(call: ItemCall, result: &zbus::Result<()>) {
    match result {
        Ok(()) => log_succeeded(call),
        Err(error) => log_failed(call, error),
    }
}

/// Sends one call with no fallback, logging it before and after.
async fn call_reported(item: &impl ItemMethods, call: ItemCall) {
    log_calling(call);
    report(call, &item.call(call).await);
}

/// Sends `call`, then `fallback` when the item rejects it, logging the outcome of each.
async fn call_with_fallback(item: &impl ItemMethods, call: ItemCall, fallback: ItemCall) {
    match item.call(call).await {
        Ok(()) => log_succeeded(call),
        Err(error) => {
            log_falling_back(
                &FailedCall {
                    call,
                    error: &error,
                },
                fallback,
            );
            report(fallback, &item.call(fallback).await);
        }
    }
}

/// A primary click: `ContextMenu` for a menu-only item, otherwise `Activate` falling back to
/// `SecondaryActivate`.
async fn invoke_primary(item: &impl ItemMethods, item_is_menu: ItemIsMenu, position: Position) {
    if item_is_menu == ItemIsMenu::MenuOnly {
        let call = ItemCall::ContextMenu(position);
        log_primary_calling(item_is_menu, call);
        report(call, &item.call(call).await);
    } else {
        log_primary_calling(item_is_menu, ItemCall::Activate(position));
        call_with_fallback(
            item,
            ItemCall::Activate(position),
            ItemCall::SecondaryActivate(position),
        )
        .await;
    }
}

/// `ContextMenu`, falling back to `SecondaryActivate` and then to `Activate`.
async fn invoke_context_menu(item: &impl ItemMethods, position: Position) {
    let call = ItemCall::ContextMenu(position);
    log_calling(call);
    match item.call(call).await {
        Ok(()) => log_succeeded(call),
        Err(error) => context_menu_fallbacks(item, position, error).await,
    }
}

/// The fallbacks of a failed `ContextMenu`: `SecondaryActivate`, then `Activate`.
async fn context_menu_fallbacks(
    item: &impl ItemMethods,
    position: Position,
    context_menu: zbus::Error,
) {
    let secondary_call = ItemCall::SecondaryActivate(position);
    let failed = FailedCall {
        call: ItemCall::ContextMenu(position),
        error: &context_menu,
    };
    log_falling_back(&failed, secondary_call);
    match item.call(secondary_call).await {
        Ok(()) => log_succeeded(secondary_call),
        Err(secondary) => {
            let earlier = EarlierFailures::new(context_menu, secondary);
            activate_last(item, position, earlier).await;
        }
    }
}

/// The last fallback of a `ContextMenu`, `Activate`; only when it fails too is the whole chain
/// logged as an error.
async fn activate_last(item: &impl ItemMethods, position: Position, earlier: EarlierFailures) {
    let call = ItemCall::Activate(position);
    match item.call(call).await {
        Ok(()) => log_succeeded(call),
        Err(activate) => log_context_menu_failed(position, &earlier.and_activate(activate)),
    }
}

/// Performs `call` on the item, at its position or (0, 0) without one. Every outcome is logged,
/// never returned: a failed D-Bus call is the item's problem, not the tray's.
pub(super) async fn invoke_action(
    proxy: &impl ItemMethods,
    item: &SystrayItem,
    call: &SystrayActionCall,
) {
    let position = call.position().unwrap_or_else(|| Position::new(0, 0));
    match plan(call.name().as_str(), position) {
        ActionPlan::Primary => invoke_primary(proxy, item.item_is_menu(), position).await,
        ActionPlan::ContextMenu => invoke_context_menu(proxy, position).await,
        ActionPlan::Single(item_call) => call_reported(proxy, item_call).await,
        ActionPlan::Unrecognized(other) => log_unrecognized(other),
    }
}

/// How long a menu may take to be read before the item is sent `ContextMenu` instead.
pub(super) const READ_LIMIT: Duration = Duration::from_secs(2);

/// Opens the menu an item publishes.
pub(super) trait MenuOpener: Send + Sync {
    /// One opening, from the click until it closes.
    type Session: Generation + Send;

    /// Reads the menu and publishes it.
    fn open(
        &self,
        session: Self::Session,
    ) -> impl Future<Output = Result<(), MenuReadError>> + Send;

    /// Ends the session of `generation`; `false` when another click already replaced it.
    fn give_up(&self, generation: u64) -> bool;

    /// How long [`Self::open`] may take.
    fn limit(&self) -> Duration {
        READ_LIMIT
    }
}

/// What tells one opening of a menu from the next.
pub(super) trait Generation {
    /// The number of this opening.
    fn generation(&self) -> u64;
}

impl Generation for Session {
    fn generation(&self) -> u64 {
        self.generation
    }
}

/// `"Menu"`: opens the published menu, or sends the `ContextMenu` chain when there is none
/// (`opening` is `None`), it cannot be read or reading it takes too long.
pub(super) async fn invoke_menu<Opener: MenuOpener>(
    item: &impl ItemMethods,
    opening: Option<(Opener, Opener::Session)>,
    position: Position,
) {
    let Some((opener, session)) = opening else {
        return invoke_context_menu(item, position).await;
    };
    let generation = session.generation();
    let outcome = tokio::time::timeout(opener.limit(), opener.open(session)).await;
    let failure = match outcome {
        Ok(Ok(())) => return,
        Ok(Err(error)) => error,
        Err(_) => MenuReadError::TooSlow,
    };
    // A click that replaced this one wants no menu from this item.
    if opener.give_up(generation) {
        log_menu_unread(&failure);
        invoke_context_menu(item, position).await;
    }
}

/// Logs a menu that could not be read, out of line to keep its caller under `cognitive_complexity`.
fn log_menu_unread(error: &MenuReadError) {
    warn!("trigger_action: Menu not read: {error}, calling ContextMenu instead");
}

/// What an action name asks of the item.
enum ActionPlan<'name> {
    /// A primary click, which depends on `ItemIsMenu`.
    Primary,
    /// `ContextMenu` with its two fallbacks.
    ContextMenu,
    /// One call with no fallback.
    Single(ItemCall),
    /// A name the tray does not know.
    Unrecognized(&'name str),
}

/// The plan for the action `name`, at `position`.
fn plan(name: &str, position: Position) -> ActionPlan<'_> {
    match name {
        "Primary" => ActionPlan::Primary,
        "Activate" => ActionPlan::Single(ItemCall::Activate(position)),
        "SecondaryActivate" => ActionPlan::Single(ItemCall::SecondaryActivate(position)),
        "ContextMenu" => ActionPlan::ContextMenu,
        "ScrollUp" => ActionPlan::Single(ItemCall::Scroll(-1, "vertical")),
        "ScrollDown" => ActionPlan::Single(ItemCall::Scroll(1, "vertical")),
        "ScrollLeft" => ActionPlan::Single(ItemCall::Scroll(-1, "horizontal")),
        "ScrollRight" => ActionPlan::Single(ItemCall::Scroll(1, "horizontal")),
        other => ActionPlan::Unrecognized(other),
    }
}

/// One method call on an item's `org.kde.StatusNotifierItem` interface, with its arguments.
/// Displays as the logs name it: `Activate(3, 4)`, `Scroll(-1, 'vertical')`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::adapters) enum ItemCall {
    /// `Activate(x, y)`.
    Activate(Position),
    /// `SecondaryActivate(x, y)`.
    SecondaryActivate(Position),
    /// `ContextMenu(x, y)`.
    ContextMenu(Position),
    /// `Scroll(delta, orientation)`.
    Scroll(i32, &'static str),
}

impl fmt::Display for ItemCall {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Activate(position)
            | Self::SecondaryActivate(position)
            | Self::ContextMenu(position) => {
                write!(
                    formatter,
                    "{}({}, {})",
                    self.method(),
                    position.x(),
                    position.y()
                )
            }
            Self::Scroll(delta, orientation) => {
                write!(formatter, "Scroll({delta}, '{orientation}')")
            }
        }
    }
}

impl ItemCall {
    /// The D-Bus method name.
    const fn method(&self) -> &'static str {
        match self {
            Self::Activate(_) => "Activate",
            Self::SecondaryActivate(_) => "SecondaryActivate",
            Self::ContextMenu(_) => "ContextMenu",
            Self::Scroll(..) => "Scroll",
        }
    }
}

/// The item side of an action: sends one [`ItemCall`] and reports whether the item accepted it.
/// The D-Bus proxy implements it; the tests use a fake item that records the calls.
pub(in crate::adapters) trait ItemMethods: Sync {
    /// Sends `call` to the item.
    fn call(&self, call: ItemCall) -> impl Future<Output = zbus::Result<()>> + Send;
}

impl ItemMethods for Proxy<'_> {
    async fn call(&self, call: ItemCall) -> zbus::Result<()> {
        match call {
            ItemCall::Activate(position)
            | ItemCall::SecondaryActivate(position)
            | ItemCall::ContextMenu(position) => {
                self.call_method(call.method(), &(position.x(), position.y()))
                    .await
            }
            ItemCall::Scroll(delta, orientation) => {
                self.call_method(call.method(), &(delta, orientation)).await
            }
        }
        .map(|_| ())
    }
}

/// The errors of a `ContextMenu` and of its `SecondaryActivate` fallback, before the last
/// fallback, `Activate`, is tried.
struct EarlierFailures {
    /// What `ContextMenu` failed with.
    context_menu: zbus::Error,
    /// What the `SecondaryActivate` fallback failed with.
    secondary: zbus::Error,
}

impl EarlierFailures {
    /// The failures of `context_menu` and of its `secondary` fallback.
    const fn new(context_menu: zbus::Error, secondary: zbus::Error) -> Self {
        Self {
            context_menu,
            secondary,
        }
    }

    /// Every failure of the chain, once `Activate` failed with `activate` too.
    fn and_activate(self, activate: zbus::Error) -> ContextMenuFailures {
        let Self {
            context_menu,
            secondary,
        } = self;
        ContextMenuFailures {
            context_menu,
            secondary,
            activate,
        }
    }
}

/// The three errors of a `ContextMenu` whose two fallbacks failed too.
struct ContextMenuFailures {
    /// What `ContextMenu` failed with.
    context_menu: zbus::Error,
    /// What the `SecondaryActivate` fallback failed with.
    secondary: zbus::Error,
    /// What the last `Activate` fallback failed with.
    activate: zbus::Error,
}

impl fmt::Display for ContextMenuFailures {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            context_menu,
            secondary,
            activate,
        } = self;
        write!(
            formatter,
            "{context_menu} (fallback SecondaryActivate: {secondary}, Activate: {activate})"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Generation, ItemCall, ItemMethods, MenuOpener, invoke_action, invoke_menu};
    use crate::adapters::menu_session::MenuReadError;
    use cranky_events::state::systray::{
        CreateSystrayItemCommand, Destination, ItemIsMenu, ObjectPath, SystrayActionCall,
        SystrayActionName, SystrayAddress, SystrayId, SystrayItem, SystrayItemParams, Title,
    };
    use cranky_primitives::geometry::Position;
    use cranky_test_utils::capture_logs;
    use std::sync::Mutex;
    use std::time::Duration;

    /// The target every line of the invoker is logged under.
    const TARGET: &str = "cranky_systray::adapters::action_invoker";

    /// An item that records every call it receives and rejects the methods it is told to.
    struct FakeItem {
        rejects: Vec<&'static str>,
        calls: Mutex<Vec<String>>,
    }

    impl ItemMethods for FakeItem {
        fn call(&self, call: ItemCall) -> impl Future<Output = zbus::Result<()>> + Send {
            self.calls.lock().unwrap().push(call.to_string());
            let rejected = self.rejects.contains(&call.method());
            let rejection =
                rejected.then(|| zbus::Error::Failure(format!("{} rejected", call.method())));
            std::future::ready(rejection.map_or(Ok(()), Err))
        }
    }

    /// An action at a position, or at none.
    struct Trigger(SystrayActionName, Option<Position>);

    /// The calls an item with `item_is_menu`, rejecting the `rejects` methods, receives when
    /// `trigger` fires.
    fn calls(trigger: Trigger, item_is_menu: ItemIsMenu, rejects: &[&'static str]) -> Vec<String> {
        calls_and_logs(trigger, item_is_menu, rejects).0
    }

    /// The calls, as `calls` returns them, and the lines logged while they were made.
    fn calls_and_logs(
        trigger: Trigger,
        item_is_menu: ItemIsMenu,
        rejects: &[&'static str],
    ) -> (Vec<String>, String) {
        let fake = FakeItem {
            rejects: rejects.to_vec(),
            calls: Mutex::new(Vec::new()),
        };
        let item = SystrayItem::new(CreateSystrayItemCommand::new(
            SystrayItemParams::new(
                SystrayId::new("item"),
                SystrayAddress::new(Destination::new(":1.1"), ObjectPath::new("/item")),
                Title::new("Item"),
            )
            .with_item_is_menu(item_is_menu),
        ));
        let Trigger(name, position) = trigger;
        let call = SystrayActionCall::new(name, position);
        let logs = capture_logs(|| {
            cranky_test_utils::block_on(invoke_action(&fake, &item, &call));
        });
        (fake.calls.into_inner().unwrap(), logs)
    }

    /// The calls a plain (activatable) item receives for `name` at (3, 4).
    fn plain(name: SystrayActionName, rejects: &[&'static str]) -> Vec<String> {
        calls(
            Trigger(name, Some(Position::new(3, 4))),
            ItemIsMenu::Activatable,
            rejects,
        )
    }

    #[test]
    fn test_invoke_action_sends_each_simple_action_once() {
        let expected = [
            (SystrayActionName::Activate, "Activate(3, 4)"),
            (
                SystrayActionName::SecondaryActivate,
                "SecondaryActivate(3, 4)",
            ),
            (SystrayActionName::ScrollUp, "Scroll(-1, 'vertical')"),
            (SystrayActionName::ScrollDown, "Scroll(1, 'vertical')"),
            (SystrayActionName::ScrollLeft, "Scroll(-1, 'horizontal')"),
            (SystrayActionName::ScrollRight, "Scroll(1, 'horizontal')"),
        ];
        for (name, call) in expected {
            // A rejected simple action has no fallback.
            assert_eq!(
                plain(name, &["Activate", "SecondaryActivate", "Scroll"]),
                [call]
            );
        }
    }

    #[test]
    fn test_invoke_action_without_position_sends_the_origin() {
        let trigger = Trigger(SystrayActionName::Activate, None);
        assert_eq!(
            calls(trigger, ItemIsMenu::Activatable, &[]),
            ["Activate(0, 0)"]
        );
    }

    #[test]
    fn test_invoke_action_primary_opens_the_menu_of_a_menu_only_item() {
        let trigger = || Trigger(SystrayActionName::Primary, Some(Position::new(3, 4)));
        assert_eq!(
            calls(trigger(), ItemIsMenu::MenuOnly, &[]),
            ["ContextMenu(3, 4)"]
        );
        // No fallback when the menu fails.
        let rejected = calls(trigger(), ItemIsMenu::MenuOnly, &["ContextMenu"]);
        assert_eq!(rejected, ["ContextMenu(3, 4)"]);
    }

    #[test]
    fn test_invoke_action_primary_falls_back_to_secondary_activate() {
        let primary = || SystrayActionName::Primary;
        assert_eq!(plain(primary(), &[]), ["Activate(3, 4)"]);
        let fallback = ["Activate(3, 4)", "SecondaryActivate(3, 4)"];
        assert_eq!(plain(primary(), &["Activate"]), fallback);
        assert_eq!(
            plain(primary(), &["Activate", "SecondaryActivate"]),
            fallback
        );
    }

    #[test]
    fn test_invoke_action_context_menu_falls_back_twice() {
        let menu = || SystrayActionName::ContextMenu;
        assert_eq!(plain(menu(), &[]), ["ContextMenu(3, 4)"]);
        let secondary = ["ContextMenu(3, 4)", "SecondaryActivate(3, 4)"];
        assert_eq!(plain(menu(), &["ContextMenu"]), secondary);
        let all = [
            "ContextMenu(3, 4)",
            "SecondaryActivate(3, 4)",
            "Activate(3, 4)",
        ];
        assert_eq!(plain(menu(), &["ContextMenu", "SecondaryActivate"]), all);
        let rejects = ["ContextMenu", "SecondaryActivate", "Activate"];
        assert_eq!(plain(menu(), &rejects), all);
    }

    #[test]
    fn test_invoke_action_ignores_an_unrecognized_action() {
        let name = SystrayActionName::Other("Bogus".to_string());
        assert_eq!(plain(name, &[]), Vec::<String>::new());
    }

    #[test]
    fn test_invoke_action_logs_a_context_menu_whose_fallbacks_all_failed() {
        let trigger = Trigger(SystrayActionName::ContextMenu, Some(Position::new(3, 4)));
        let rejects = ["ContextMenu", "SecondaryActivate", "Activate"];
        let (_, logs) = calls_and_logs(trigger, ItemIsMenu::Activatable, &rejects);
        assert_eq!(
            logs,
            format!(
                "DEBUG {TARGET}: trigger_action: Calling ContextMenu(3, 4) on D-Bus\n \
                 WARN {TARGET}: trigger_action: ContextMenu(3, 4) failed: ContextMenu rejected, \
                 attempting SecondaryActivate(3, 4)\n\
                 ERROR {TARGET}: trigger_action: ContextMenu(3, 4) failed: ContextMenu rejected \
                 (fallback SecondaryActivate: SecondaryActivate rejected, Activate: Activate \
                 rejected)\n"
            )
        );
    }

    #[test]
    fn test_invoke_action_logs_a_primary_falling_back_to_secondary_activate() {
        let trigger = Trigger(SystrayActionName::Primary, Some(Position::new(3, 4)));
        let (_, logs) = calls_and_logs(trigger, ItemIsMenu::Activatable, &["Activate"]);
        assert_eq!(
            logs,
            format!(
                "DEBUG {TARGET}: trigger_action: item_is_menu=false, calling Activate(3, 4) on \
                 D-Bus\n \
                 WARN {TARGET}: trigger_action: Activate(3, 4) failed: Activate rejected, \
                 attempting SecondaryActivate(3, 4)\n\
                 DEBUG {TARGET}: trigger_action: SecondaryActivate(3, 4) succeeded\n"
            )
        );
    }

    /// How an opener answers.
    #[derive(Clone, Copy)]
    enum Reading {
        Succeeds,
        Fails,
        Hangs,
    }

    /// An opener that answers as `reading` says, and is or is not still wanted afterwards.
    struct FakeOpener {
        reading: Reading,
        replaced: Replaced,
    }

    /// Whether another click came while the menu was being read.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Replaced {
        Already,
        Never,
    }

    impl Generation for u64 {
        fn generation(&self) -> u64 {
            *self
        }
    }

    impl MenuOpener for FakeOpener {
        type Session = u64;

        async fn open(&self, _session: u64) -> Result<(), MenuReadError> {
            match self.reading {
                Reading::Succeeds => Ok(()),
                Reading::Fails => Err(MenuReadError::Bus(zbus::Error::Failure("gone".into()))),
                Reading::Hangs => std::future::pending().await,
            }
        }

        fn give_up(&self, _generation: u64) -> bool {
            self.replaced == Replaced::Never
        }

        fn limit(&self) -> Duration {
            Duration::from_millis(10)
        }
    }

    /// The calls an item receives for `"Menu"` with `opener`, every call accepted or not.
    fn menu_calls(opener: Option<FakeOpener>, rejects: &[&'static str]) -> Vec<String> {
        let fake = FakeItem {
            rejects: rejects.to_vec(),
            calls: Mutex::new(Vec::new()),
        };
        let opening = opener.map(|opener| (opener, 1));
        cranky_test_utils::block_on(invoke_menu(&fake, opening, Position::new(3, 4)));
        fake.calls.into_inner().unwrap()
    }

    const fn opener(reading: Reading) -> FakeOpener {
        FakeOpener {
            reading,
            replaced: Replaced::Never,
        }
    }

    #[test]
    fn test_a_readable_menu_sends_the_item_nothing() {
        assert_eq!(
            menu_calls(Some(opener(Reading::Succeeds)), &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn test_no_menu_a_failed_read_and_a_slow_one_get_the_whole_context_menu_chain() {
        let rejects = ["ContextMenu", "SecondaryActivate"];
        let chain = [
            "ContextMenu(3, 4)",
            "SecondaryActivate(3, 4)",
            "Activate(3, 4)",
        ];
        assert_eq!(menu_calls(None, &rejects), chain);
        assert_eq!(menu_calls(Some(opener(Reading::Fails)), &rejects), chain);
        assert_eq!(menu_calls(Some(opener(Reading::Hangs)), &rejects), chain);
    }

    #[test]
    fn test_a_failed_read_of_a_replaced_menu_sends_nothing() {
        let replaced = FakeOpener {
            reading: Reading::Fails,
            replaced: Replaced::Already,
        };
        assert_eq!(menu_calls(Some(replaced), &[]), Vec::<String>::new());
    }
}
