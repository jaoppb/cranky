//! What the `"Menu"` action does on the adapter: open the published menu, or fall back.
use super::action_invoker::invoke_menu;
use super::menu_controller::Session;
use super::menu_session::{MenuSource, Opening};
use super::sni_adapter::SniAdapter;
use super::sni_proxy::StatusNotifierItemProxy;
use cranky_events::state::systray::{ObjectPath, SystrayActionCall, SystrayItem};
use cranky_primitives::geometry::Position;

/// The item's `IconThemePath`, which its menu icons are looked up in first.
async fn theme_path(conn: &zbus::Connection, item: &SystrayItem) -> zbus::Result<String> {
    let proxy = StatusNotifierItemProxy::builder(conn)
        .destination(item.destination().as_str().to_string())
        .path(item.path().as_str().to_string())
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?;
    proxy.icon_theme_path().await
}

/// The `ContextMenu` chain, for an item with no menu to read.
async fn context_menu_only(proxy: zbus::Proxy<'static>, position: Position) {
    invoke_menu(&proxy, None::<(Opening, _)>, position).await;
}

/// The item an action is for and how to reach it.
pub(super) struct Target {
    pub(super) conn: zbus::Connection,
    /// The item's `org.kde.StatusNotifierItem`.
    pub(super) proxy: zbus::Proxy<'static>,
    pub(super) item: SystrayItem,
}

/// Where the menu `item` publishes at `path` lives; its icon theme path is read later.
fn source_of(conn: &zbus::Connection, (item, path): (&SystrayItem, &ObjectPath)) -> MenuSource {
    MenuSource {
        conn: conn.clone(),
        destination: item.destination().as_str().to_string(),
        path: path.as_str().to_string(),
        theme_path: None,
    }
}

impl SniAdapter {
    /// The session and place of the menu `call` asks for; `None` once there is nothing to open:
    /// the click closed it, or the item publishes none, which gets the `ContextMenu` chain.
    fn menu_to_open(
        &self,
        target: &Target,
        call: &SystrayActionCall,
    ) -> Option<(Session, MenuSource)> {
        let item = &target.item;
        let Some((path, monitor)) = item.menu_path().zip(call.monitor()) else {
            self.menus.close();
            tokio::spawn(context_menu_only(target.proxy.clone(), position_of(call)));
            return None;
        };
        let session = self.menus.toggle((item.id().clone(), monitor.clone()))?;
        Some((session, source_of(&target.conn, (item, path))))
    }

    /// Opens or closes the menu of `target` in a task of its own, so a slow app holds up
    /// nothing.
    pub(super) fn open_menu(&self, target: Target, call: &SystrayActionCall) {
        let Some((session, mut source)) = self.menu_to_open(&target, call) else {
            return;
        };
        let (controller, items) = (self.menus.clone(), self.items_rx());
        let position = position_of(call);
        tokio::spawn(async move {
            source.theme_path = theme_path(&target.conn, &target.item).await.ok();
            let opening = Opening {
                source,
                controller,
                items,
            };
            invoke_menu(&target.proxy, Some((opening, session)), position).await;
        });
    }
}

/// Where the click was, or the origin.
fn position_of(call: &SystrayActionCall) -> Position {
    call.position().unwrap_or_else(|| Position::new(0, 0))
}
