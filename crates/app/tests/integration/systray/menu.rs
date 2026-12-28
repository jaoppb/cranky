//! A tray menu published over `com.canonical.dbusmenu`, read by the adapter on the private bus.

use super::item::Call;
use super::tray::Tray;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure_eq, within};
use async_trait::async_trait;
use cranky_events::state::systray::{MenuEntry, MenuEntryId, MenuRequest, SystrayMenu};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use zbus::message::{Header, Message};
use zbus::names::{InterfaceName, MemberName};
use zbus::object_server::{DispatchResult, Interface, SignalEmitter};
use zbus::{BoxDBusError, ObjectServer, OwnedVariant, Variant, fdo};

/// Where the fake item says its menu is.
pub(crate) const PATH: &str = "/Menu";

/// What the tray asked of the menu.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MenuCall {
    AboutToShow(i32),
    Event(i32, String),
}

type Node = (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>);

/// A menu of an entry, numbered 1, and a submenu, numbered 2, holding entry 3.
pub(crate) struct FakeMenu {
    label: Arc<Mutex<String>>,
    calls: mpsc::UnboundedSender<MenuCall>,
}

fn property(value: impl Into<Variant<'static>>) -> Outcome<OwnedVariant> {
    value.into().try_into().context("menu property")
}

fn node(id: i32, pairs: [(&str, &str); 2], children: Vec<OwnedVariant>) -> Outcome<OwnedVariant> {
    let mut props = HashMap::new();
    for (name, value) in pairs {
        props.insert(name.to_string(), property(value.to_string())?);
    }
    property(Variant::from((id, props, children)))
}

fn layout(label: &str) -> Outcome<Node> {
    let inner = node(3, [("label", "Inner"), ("type", "standard")], Vec::new())?;
    let first = node(1, [("label", label), ("type", "standard")], Vec::new())?;
    let more = [("label", "More"), ("children-display", "submenu")];
    let more = node(2, more, vec![inner])?;
    Ok((0, HashMap::new(), vec![first, more]))
}

const INTERFACE: &str = "com.canonical.dbusmenu";

/// The arguments of `GetLayout`.
type LayoutAsked = (i32, i32, Vec<String>);

/// The arguments of `Event`.
type EventSent = (i32, String, OwnedVariant, u32);

/// The arguments of a call.
fn arguments<T>(message: &Message) -> fdo::Result<T>
where
    T: for<'body> serde::Deserialize<'body> + zbus::Type,
{
    let body = message.body().deserialize();
    body.map_err(|error| fdo::Error::InvalidArgs(error.to_string()))
}

impl FakeMenu {
    fn about_to_show(&self, message: &Message) -> fdo::Result<bool> {
        let (id,): (i32,) = arguments(message)?;
        // The receiver only goes away when the case is over.
        let _ = self.calls.send(MenuCall::AboutToShow(id));
        Ok(false)
    }

    fn label_now(&self) -> String {
        let held = self.label.lock();
        held.map_or_else(|_| String::new(), |label| label.clone())
    }

    fn get_layout(&self, message: &Message) -> fdo::Result<(u32, Node)> {
        let _: LayoutAsked = arguments(message)?;
        let label = self.label_now();
        let root = layout(&label);
        root.map(|root| (1, root))
            .map_err(|error| fdo::Error::Failed(error.to_string()))
    }

    fn event(&self, message: &Message) -> fdo::Result<()> {
        let (id, event, _data, _time): EventSent = arguments(message)?;
        let _ = self.calls.send(MenuCall::Event(id, event));
        Ok(())
    }
}

/// Answers `message` with `reply`.
fn answer<'call, T>(
    (connection, message): (&'call zbus::Connection, &'call Message),
    reply: fdo::Result<T>,
) -> DispatchResult<'call>
where
    T: serde::Serialize + zbus::DynamicType + Send + Sync + 'call,
{
    DispatchResult::new_async(connection, message, std::future::ready(reply))
}

/// Written by hand, as the macro cannot take the arguments of these methods under the lint rules.
#[async_trait]
impl Interface for FakeMenu {
    fn name() -> InterfaceName<'static> {
        InterfaceName::from_static_str_unchecked(INTERFACE)
    }

    async fn get(
        &self,
        _property_name: &str,
        _server: &ObjectServer,
        _connection: &zbus::Connection,
        _header: Option<&Header<'_>>,
        _emitter: &SignalEmitter<'_>,
    ) -> Option<Result<OwnedVariant, BoxDBusError>> {
        None
    }

    async fn get_all(
        &self,
        _object_server: &ObjectServer,
        _connection: &zbus::Connection,
        _header: Option<&Header<'_>>,
        _emitter: &SignalEmitter<'_>,
    ) -> fdo::Result<HashMap<String, OwnedVariant>> {
        Ok(HashMap::new())
    }

    async fn set_mut(
        &mut self,
        _property_name: &str,
        _value: &Variant<'_>,
        _object_server: &ObjectServer,
        _connection: &zbus::Connection,
        _header: Option<&Header<'_>>,
        _emitter: &SignalEmitter<'_>,
    ) -> Option<Result<(), BoxDBusError>> {
        None
    }

    fn call<'call>(
        &'call self,
        _server: &'call ObjectServer,
        connection: &'call zbus::Connection,
        message: &'call Message,
        name: MemberName<'call>,
    ) -> DispatchResult<'call> {
        let call = (connection, message);
        match name.as_str() {
            "AboutToShow" => answer(call, self.about_to_show(message)),
            "GetLayout" => answer(call, self.get_layout(message)),
            "Event" => answer(call, self.event(message)),
            _ => DispatchResult::NotFound,
        }
    }

    fn call_mut<'call>(
        &'call mut self,
        _server: &'call ObjectServer,
        _connection: &'call zbus::Connection,
        _message: &'call Message,
        _name: MemberName<'call>,
    ) -> DispatchResult<'call> {
        DispatchResult::NotFound
    }

    fn introspect_to_writer(&self, writer: &mut dyn std::fmt::Write, _level: usize) {
        // Writing into the string zbus gives cannot fail.
        let _ = writeln!(writer, "<interface name=\"{INTERFACE}\"/>");
    }
}

/// The fake menu as the case holds it.
pub(crate) struct MenuService {
    label: Arc<Mutex<String>>,
    calls: mpsc::UnboundedReceiver<MenuCall>,
}

impl MenuService {
    /// Serves the menu at [`PATH`] on `connection`, its first entry labelled `Open`.
    pub(crate) async fn serve(connection: &zbus::Connection) -> Outcome<Self> {
        let label = Arc::new(Mutex::new("Open".to_string()));
        let (sender, calls) = mpsc::unbounded_channel();
        let menu = FakeMenu {
            label: Arc::clone(&label),
            calls: sender,
        };
        connection
            .object_server()
            .at(PATH, menu)
            .await
            .context("menu: serve")?;
        Ok(Self { label, calls })
    }

    async fn expect_call(&mut self, expected: MenuCall) -> Outcome {
        let call = within("the menu to be called", self.calls.recv())
            .await?
            .context("the menu call channel closed")?;
        ensure_eq("call received by the menu", &call, &expected)
    }

    /// Changes the first entry's label and announces it with `LayoutUpdated`.
    async fn relabel(&self, connection: &zbus::Connection, label: &str) -> Outcome {
        if let Ok(mut held) = self.label.lock() {
            *held = label.to_string();
        }
        connection
            .emit_signal(
                None::<&str>,
                PATH,
                INTERFACE,
                "LayoutUpdated",
                &(2_u32, 0_i32),
            )
            .await
            .context("menu: emit LayoutUpdated")
    }
}

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(menu::publishes_the_menu_and_clicks_reach_the_app),
        case!(menu::republishes_on_a_layout_update_and_closes_with_the_item),
        case!(menu::an_item_with_no_menu_object_gets_context_menu),
    ]
}

fn label(menu: &SystrayMenu) -> Option<&str> {
    menu.entries().first().map(MenuEntry::label)
}

/// A tray with an item that publishes a menu, its menu opened.
async fn opened() -> Outcome<(Tray, MenuService)> {
    let mut tray = Tray::with_item().await?;
    let mut menu = tray.serve_menu().await?;
    tray.open_menu().await?;
    tray.menu_until(|open| open.and_then(label) == Some("Open"))
        .await?;
    menu.expect_call(MenuCall::AboutToShow(0)).await?;
    Ok((tray, menu))
}

/// Opens the submenu 2, which the app is told is about to show.
async fn open_submenu(tray: &mut Tray, menu: &mut MenuService) -> Outcome {
    let more = MenuEntryId::new(2);
    tray.menu_request(MenuRequest::Open(more)).await;
    tray.menu_until(|open| open.is_some_and(|open| open.open() == [more]))
        .await?;
    menu.expect_call(MenuCall::AboutToShow(2)).await
}

pub(crate) async fn publishes_the_menu_and_clicks_reach_the_app() -> Outcome {
    let (mut tray, mut menu) = opened().await?;
    open_submenu(&mut tray, &mut menu).await?;
    tray.menu_request(MenuRequest::Activate(MenuEntryId::new(3)))
        .await;
    menu.expect_call(MenuCall::Event(3, "clicked".to_string()))
        .await?;
    tray.menu_until(|open| open.is_none()).await?;
    tray.expect_only_calls(Vec::new()).await
}

pub(crate) async fn republishes_on_a_layout_update_and_closes_with_the_item() -> Outcome {
    let (mut tray, menu) = opened().await?;
    menu.relabel(tray.item_connection(), "Renamed").await?;
    tray.menu_until(|open| open.and_then(label) == Some("Renamed"))
        .await?;
    tray.close_item_and_wait_for_the_menu().await
}

pub(crate) async fn an_item_with_no_menu_object_gets_context_menu() -> Outcome {
    let mut tray = Tray::with_item().await?;
    tray.open_menu().await?;
    tray.expect_call(Call::ContextMenu(5, 6)).await
}
