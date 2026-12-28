//! One open menu against its app: reads the layout, follows the app's updates and carries out
//! requests, until the menu closes or its item leaves.
use super::action_invoker::{MenuOpener, READ_LIMIT};
use super::menu_controller::{MenuController, Session};
use super::menu_icons::with_icons;
use super::menu_layout::{MAX_DEPTH, parse_layout};
use super::menu_proxy::DbusMenu;
use super::menu_state::{Activation, OpenMenu, Submenu};
use super::sni_proxy::StatusNotifierItemProxy;
use cranky_events::state::systray::{
    MenuEntry, MenuEntryId, MenuRequest, SystrayMenu, SystrayState,
};
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::{Notify, watch};
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_stream::{Stream, StreamExt};

/// How long updates are left to pile up before the menu is read again, so a flood of them is
/// read a few times a second, never one by one.
const SETTLE: Duration = Duration::from_millis(50);

/// Why a menu could not be read.
#[derive(Debug, Error)]
pub(super) enum MenuReadError {
    #[error("{0}")]
    Bus(#[from] zbus::Error),
    #[error("the app did not answer within {} seconds", READ_LIMIT.as_secs())]
    TooSlow,
}

/// Where a menu lives and how to read its entries' icons.
#[derive(Debug, Clone)]
pub(super) struct MenuSource {
    pub(super) conn: zbus::Connection,
    pub(super) destination: String,
    pub(super) path: String,
    /// The object path of the item itself, whose `IconThemePath` its menu icons are looked up
    /// in first.
    pub(super) item_path: String,
}

impl MenuSource {
    async fn connect(&self) -> zbus::Result<DbusMenu> {
        let address = (self.destination.clone(), self.path.clone());
        DbusMenu::new(&self.conn, address).await
    }

    /// The item's `IconThemePath`.
    async fn theme_path(&self) -> zbus::Result<String> {
        let proxy = StatusNotifierItemProxy::builder(&self.conn)
            .destination(self.destination.clone())
            .path(self.item_path.clone())
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        proxy.icon_theme_path().await
    }
}

/// A connected menu and what it was last read to hold.
struct Menu {
    proxy: DbusMenu,
    theme_path: Option<String>,
}

impl Menu {
    async fn read(&self) -> Result<Vec<MenuEntry>, MenuReadError> {
        let (_, _, children) = self.proxy.layout(i32::from(MAX_DEPTH)).await?;
        Ok(with_icons(parse_layout(&children), self.theme_path.clone()).await)
    }

    async fn read_in_time(&self) -> Result<Vec<MenuEntry>, MenuReadError> {
        timeout(READ_LIMIT, self.read())
            .await
            .unwrap_or(Err(MenuReadError::TooSlow))
    }

    /// Tells the app an entry was chosen; a failure is logged.
    async fn clicked(&self, id: MenuEntryId) {
        match timeout(READ_LIMIT, self.proxy.clicked(id.get())).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => log_click_failed(&error.into()),
            Err(_) => log_click_failed(&MenuReadError::TooSlow),
        }
    }

    /// Whether the app says the submenu of `id`, about to be shown, has to be read again.
    async fn needs_update(&self, id: MenuEntryId) -> bool {
        let asked = timeout(READ_LIMIT, self.proxy.about_to_show(id.get())).await;
        matches!(asked, Ok(Ok(true)))
    }

    /// Notifies `dirty` of every update the app announces, for as long as the set lives.
    async fn watch_updates(&self, dirty: Arc<Notify>) -> zbus::Result<JoinSet<()>> {
        let proxy = self.proxy.proxy();
        let layout = proxy.receive_signal("LayoutUpdated").await?;
        let properties = proxy.receive_signal("ItemsPropertiesUpdated").await?;
        let updates = layout.map(|_| ()).merge(properties.map(|_| ()));
        let mut tasks = JoinSet::new();
        tasks.spawn(forward(updates, dirty));
        Ok(tasks)
    }
}

/// Notifies `dirty` of each of `updates`.
async fn forward(mut updates: impl Stream<Item = ()> + Unpin + Send, dirty: Arc<Notify>) {
    while updates.next().await.is_some() {
        dirty.notify_one();
    }
}

/// The session of one open menu.
struct Follower {
    menu: Menu,
    controller: MenuController,
    session: Session,
    state: OpenMenu,
    items: watch::Receiver<SystrayState>,
    dirty: Arc<Notify>,
}

impl Follower {
    fn publish(&self) {
        let menu = SystrayMenu::new(
            self.session.owner.clone(),
            self.state.entries().to_vec(),
            self.state.open().to_vec(),
        );
        self.controller.publish(self.session.generation, menu);
    }

    fn item_left(&mut self) -> bool {
        let items = self.items.borrow_and_update();
        !items.items().contains_key(&self.session.owner.0)
    }

    async fn reread(&mut self) {
        tokio::time::sleep(SETTLE).await;
        match self.menu.read_in_time().await {
            Ok(entries) => {
                self.state.replace(entries);
                self.publish();
            }
            Err(error) => log_reread_failed(&error),
        }
    }

    async fn activate(&self, id: MenuEntryId) -> ControlFlow<()> {
        match self.state.activate(id) {
            Activation::Ignored => log_ignored(id),
            Activation::Stays => self.menu.clicked(id).await,
            Activation::Closes => {
                self.controller.end(self.session.generation);
                self.menu.clicked(id).await;
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }

    async fn open(&mut self, id: MenuEntryId) {
        match self.state.open_submenu(id) {
            Submenu::Ignored => log_ignored(id),
            Submenu::Closed => self.publish(),
            Submenu::Opened => self.show_submenu(id).await,
        }
    }

    /// Publishes the newly open submenu of `id`, then reads it again if the app asks.
    async fn show_submenu(&mut self, id: MenuEntryId) {
        self.publish();
        if self.menu.needs_update(id).await {
            self.reread().await;
        }
    }

    async fn handle(&mut self, request: MenuRequest) -> ControlFlow<()> {
        match request {
            MenuRequest::Activate(id) => return self.activate(id).await,
            MenuRequest::Open(id) => self.open(id).await,
            MenuRequest::Close => return ControlFlow::Break(()),
        }
        ControlFlow::Continue(())
    }

    /// Ends the session when the tray changed and the item is gone, or the tray itself is.
    fn after_items(&mut self, changed: &Result<(), watch::error::RecvError>) -> ControlFlow<()> {
        if changed.is_err() || self.item_left() {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }

    /// Waits for the next thing that happens to the menu and applies it.
    async fn step(&mut self) -> ControlFlow<()> {
        let dirty = Arc::clone(&self.dirty);
        tokio::select! {
            request = self.session.requests.recv() => match request {
                Some(request) => return self.handle(request).await,
                None => return ControlFlow::Break(()),
            },
            () = dirty.notified() => self.reread().await,
            changed = self.items.changed() => {
                return self.after_items(&changed);
            }
        }
        ControlFlow::Continue(())
    }

    /// Follows the menu until it closes; `updates` unsubscribes when this returns.
    async fn follow(mut self, updates: JoinSet<()>) {
        // The item may have left while the menu was being read.
        let mut left = self.item_left();
        while !left {
            left = self.step().await.is_break();
        }
        self.controller.end(self.session.generation);
        drop(updates);
    }
}

/// Opens the menu of a session: what [`super::action_invoker::invoke_menu`] runs.
pub(super) struct Opening {
    pub(super) source: MenuSource,
    pub(super) controller: MenuController,
    pub(super) items: watch::Receiver<SystrayState>,
}

impl MenuOpener for Opening {
    type Session = Session;

    async fn open(&self, session: Session) -> Result<(), MenuReadError> {
        let menu = Menu {
            proxy: self.source.connect().await?,
            theme_path: self.source.theme_path().await.ok(),
        };
        let dirty = Arc::new(Notify::new());
        // Subscribed before the read, so no update after it is missed.
        let updates = menu.watch_updates(Arc::clone(&dirty)).await?;
        // An app without `AboutToShow` still has a menu to read.
        drop(menu.proxy.about_to_show(0).await);
        let mut state = OpenMenu::default();
        state.replace(menu.read().await?);
        let follower = Follower {
            menu,
            controller: self.controller.clone(),
            session,
            state,
            items: self.items.clone(),
            dirty,
        };
        follower.publish();
        tokio::spawn(follower.follow(updates));
        Ok(())
    }

    fn give_up(&self, generation: u64) -> bool {
        self.controller.end(generation)
    }
}

/// Logs a request for an entry that cannot take it, out of line to keep its caller under `cognitive_complexity`.
fn log_ignored(id: MenuEntryId) {
    tracing::debug!(
        "Ignored a tray menu request for entry {}: not open to it",
        id.get()
    );
}

/// Logs a click the app did not take, out of line to keep its caller under `cognitive_complexity`.
fn log_click_failed(error: &MenuReadError) {
    tracing::warn!("Tray menu click not delivered: {error}");
}

/// Logs an update that could not be read, out of line to keep its caller under `cognitive_complexity`.
fn log_reread_failed(error: &MenuReadError) {
    tracing::warn!("Tray menu update not read: {error}");
}
