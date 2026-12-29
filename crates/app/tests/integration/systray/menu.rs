//! A tray menu published over `com.canonical.dbusmenu`, read by the adapter on the private bus.

use super::item::Call;
use super::tray::Tray;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq, within};
use async_trait::async_trait;
use cranky_events::state::systray::{MenuEntry, MenuEntryId, MenuRequest, SystrayMenu};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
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
    GetLayout,
    Event(i32, String),
}

type Node = (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>);

/// A red PNG of one pixel.
const ICON: [u8; 70] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// What `AboutToShow` answers for a submenu.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Layout {
    #[default]
    Current,
    Stale,
}

/// What the case can change on a served menu.
#[derive(Default)]
struct Served {
    label: String,
    submenu: Layout,
}

/// A menu of an entry, numbered 1, with an icon, and a submenu, numbered 2, holding entry 3.
pub(crate) struct FakeMenu {
    served: Arc<Mutex<Served>>,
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

/// Entry 1, labelled `label`, with [`ICON`] as its `icon-data`.
fn first_entry(label: &str) -> Outcome<OwnedVariant> {
    let mut props = HashMap::new();
    props.insert("label".to_string(), property(label.to_string())?);
    props.insert("icon-data".to_string(), property(ICON.to_vec())?);
    property(Variant::from((1_i32, props, Vec::<OwnedVariant>::new())))
}

fn layout(label: &str) -> Outcome<Node> {
    let inner = node(3, [("label", "Inner"), ("type", "standard")], Vec::new())?;
    let more = [("label", "More"), ("children-display", "submenu")];
    let more = node(2, more, vec![inner])?;
    Ok((0, HashMap::new(), vec![first_entry(label)?, more]))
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
    fn record(&self, call: MenuCall) {
        // The receiver only goes away when the case is over.
        let _ = self.calls.send(call);
    }

    fn served<T>(&self, read: impl Fn(&Served) -> T) -> fdo::Result<T> {
        let held = self.served.lock();
        held.map(|served| read(&served))
            .map_err(|error| fdo::Error::Failed(error.to_string()))
    }

    fn about_to_show(&self, message: &Message) -> fdo::Result<bool> {
        let (id,): (i32,) = arguments(message)?;
        self.record(MenuCall::AboutToShow(id));
        let submenu = self.served(|served| served.submenu)?;
        Ok(id != 0 && submenu == Layout::Stale)
    }

    fn get_layout(&self, message: &Message) -> fdo::Result<(u32, Node)> {
        let _: LayoutAsked = arguments(message)?;
        self.record(MenuCall::GetLayout);
        let root = layout(&self.served(|served| served.label.clone())?);
        root.map(|root| (1, root))
            .map_err(|error| fdo::Error::Failed(error.to_string()))
    }

    fn event(&self, message: &Message) -> fdo::Result<()> {
        let (id, event, _data, _time): EventSent = arguments(message)?;
        self.record(MenuCall::Event(id, event));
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
    served: Arc<Mutex<Served>>,
    calls: mpsc::UnboundedReceiver<MenuCall>,
}

impl MenuService {
    /// Serves the menu at [`PATH`] on `connection`, its first entry labelled `Open`.
    pub(crate) async fn serve(connection: &zbus::Connection) -> Outcome<Self> {
        let served = Arc::new(Mutex::new(Served {
            label: "Open".to_string(),
            submenu: Layout::Current,
        }));
        let (sender, calls) = mpsc::unbounded_channel();
        let menu = FakeMenu {
            served: Arc::clone(&served),
            calls: sender,
        };
        connection
            .object_server()
            .at(PATH, menu)
            .await
            .context("menu: serve")?;
        Ok(Self { served, calls })
    }

    async fn next_call(&mut self) -> Outcome<MenuCall> {
        within("the menu to be called", self.calls.recv())
            .await?
            .context("the menu call channel closed")
    }

    async fn expect_call(&mut self, expected: MenuCall) -> Outcome {
        let call = self.next_call().await?;
        ensure_eq("call received by the menu", &call, &expected)
    }

    /// The `GetLayout` calls received before the next call of another kind, which must be
    /// `last`.
    async fn reads_before(&mut self, last: MenuCall) -> Outcome<usize> {
        let mut reads = 0_usize;
        let mut call = self.next_call().await?;
        while call == MenuCall::GetLayout {
            reads = reads.saturating_add(1);
            call = self.next_call().await?;
        }
        ensure_eq("call after the reads", &call, &last)?;
        Ok(reads)
    }

    fn change(&self, change: impl FnOnce(&mut Served)) {
        if let Ok(mut served) = self.served.lock() {
            change(&mut served);
        }
    }

    fn set_label(&self, label: &str) {
        self.change(|served| served.label = label.to_string());
    }
}

async fn layout_updated(connection: &zbus::Connection) -> Outcome {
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

async fn properties_updated(connection: &zbus::Connection) -> Outcome {
    let updated: Vec<(i32, HashMap<String, OwnedVariant>)> = Vec::new();
    let removed: Vec<(i32, Vec<String>)> = Vec::new();
    let body = (updated, removed);
    connection
        .emit_signal(
            None::<&str>,
            PATH,
            INTERFACE,
            "ItemsPropertiesUpdated",
            &body,
        )
        .await
        .context("menu: emit ItemsPropertiesUpdated")
}

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(menu::publishes_the_menu_and_clicks_reach_the_app),
        case!(menu::republishes_on_a_layout_update_and_closes_with_the_item),
        case!(menu::an_item_with_no_menu_object_gets_context_menu),
        case!(menu::a_submenu_that_asks_for_it_is_read_again),
        case!(menu::a_property_update_republishes),
        case!(menu::a_closed_menu_is_not_read_again),
        case!(menu::a_burst_of_updates_is_read_a_few_times),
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
    menu.expect_call(MenuCall::GetLayout).await?;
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
    tray.menu_until(|open| open.is_some_and(has_the_icon))
        .await?;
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
    menu.set_label("Renamed");
    layout_updated(tray.item_connection()).await?;
    tray.menu_until(|open| open.and_then(label) == Some("Renamed"))
        .await?;
    tray.close_item_and_wait_for_the_menu().await
}

pub(crate) async fn an_item_with_no_menu_object_gets_context_menu() -> Outcome {
    let mut tray = Tray::with_item().await?;
    tray.open_menu().await?;
    tray.expect_call(Call::ContextMenu(5, 6)).await
}

pub(crate) async fn a_submenu_that_asks_for_it_is_read_again() -> Outcome {
    let (mut tray, mut menu) = opened().await?;
    menu.change(|served| served.submenu = Layout::Stale);
    open_submenu(&mut tray, &mut menu).await?;
    menu.expect_call(MenuCall::GetLayout).await
}

pub(crate) async fn a_property_update_republishes() -> Outcome {
    let (mut tray, mut menu) = opened().await?;
    menu.set_label("Renamed");
    properties_updated(tray.item_connection()).await?;
    tray.menu_until(|open| open.and_then(label) == Some("Renamed"))
        .await?;
    menu.expect_call(MenuCall::GetLayout).await
}

/// How long a read that should not happen is waited for: many times what one takes to start.
const QUIET: Duration = Duration::from_millis(500);

pub(crate) async fn a_closed_menu_is_not_read_again() -> Outcome {
    let (mut tray, mut menu) = opened().await?;
    tray.menu_request(MenuRequest::Close).await;
    tray.menu_until(|open| open.is_none()).await?;
    menu.set_label("Renamed");
    layout_updated(tray.item_connection()).await?;
    properties_updated(tray.item_connection()).await?;
    tokio::time::sleep(QUIET).await;
    ensure_eq("call after the close", &menu.calls.try_recv().ok(), &None)
}

/// Announces `count` new layouts at once, the first entry of the `n`th labelled `Label n`.
async fn burst(tray: &Tray, menu: &MenuService, count: u8) -> Outcome {
    for number in 1..=count {
        menu.set_label(&format!("Label {number}"));
        layout_updated(tray.item_connection()).await?;
    }
    Ok(())
}

pub(crate) async fn a_burst_of_updates_is_read_a_few_times() -> Outcome {
    let (mut tray, mut menu) = opened().await?;
    burst(&tray, &menu, 100).await?;
    tray.menu_until(|open| open.and_then(label) == Some("Label 100"))
        .await?;
    tray.menu_request(MenuRequest::Activate(MenuEntryId::new(1)))
        .await;
    let click = MenuCall::Event(1, "clicked".to_string());
    let reads = menu.reads_before(click).await?;
    ensure(
        || (1..=10).contains(&reads),
        || format!("{reads} reads for 100 updates"),
    )
}

fn has_the_icon(menu: &SystrayMenu) -> bool {
    let icon = menu.entries().first().and_then(MenuEntry::icon);
    icon.is_some_and(|icon| icon.data() == [255, 0, 0, 255])
}
