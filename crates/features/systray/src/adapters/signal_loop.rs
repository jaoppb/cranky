use super::sni_event::SniEvent;
use super::sni_proxy::StatusNotifierItemProxy;
use super::tray_items::TrayItems;
use cranky_events::state::systray::SystrayId;
use std::ops::ControlFlow;
use tokio_stream::{Stream, StreamExt};

/// A change signal that carries nothing, boxed so tests can stand in for the D-Bus stream.
pub(super) type Signal = Box<dyn Stream<Item = ()> + Unpin + Send>;

/// The `NewStatus` signal, reduced to the status text it carried.
pub(super) type StatusSignal = Box<dyn Stream<Item = String> + Unpin + Send>;

/// Boxes `stream` as a [`Signal`], dropping what it carried.
fn signal<S>(stream: S) -> Signal
where
    S: Stream + Unpin + Send + 'static,
{
    Box::new(stream.map(|_| ()))
}

/// The change signals of an item's title, icon, status and icon theme path, subscribed in that
/// order.
pub(super) struct TitleIconStatusSignals {
    pub(super) title: Signal,
    pub(super) icon: Signal,
    pub(super) status: StatusSignal,
    pub(super) theme_path: Signal,
}

/// The change signals of an item's attention icon, overlay icon, tool tip and menu, subscribed in
/// that order, after [`TitleIconStatusSignals`].
pub(super) struct AttentionOverlayTipMenuSignals {
    pub(super) attention_icon: Signal,
    pub(super) overlay_icon: Signal,
    pub(super) tool_tip: Signal,
    pub(super) menu: Signal,
}

/// The stream a subscription returned, or `None` after logging that it failed.
fn subscribed<T>(subscription: zbus::Result<T>, signal: &str, id: &str) -> Option<T> {
    let Ok(stream) = subscription else {
        tracing::error!("Failed to subscribe to {signal} for {id}");
        return None;
    };
    Some(stream)
}

impl TitleIconStatusSignals {
    /// Subscribes to each signal in turn, stopping at the first that fails.
    async fn subscribe(proxy: &StatusNotifierItemProxy<'static>, id: &str) -> Option<Self> {
        let title = subscribed(proxy.receive_new_title().await, "new_title", id)?;
        let icon = subscribed(proxy.receive_new_icon().await, "new_icon", id)?;
        let status = subscribed(proxy.receive_new_status().await, "new_status", id)?;
        let theme_path = proxy.receive_new_icon_theme_path().await;
        let theme_path = subscribed(theme_path, "new_icon_theme_path", id)?;
        let status = status.map(|sig| sig.args().map_or_default(|args| args.status().clone()));
        Some(Self {
            title: signal(title),
            icon: signal(icon),
            status: Box::new(status),
            theme_path: signal(theme_path),
        })
    }
}

impl AttentionOverlayTipMenuSignals {
    /// Subscribes to each signal in turn, stopping at the first that fails.
    async fn subscribe(proxy: &StatusNotifierItemProxy<'static>, id: &str) -> Option<Self> {
        let attention_icon = proxy.receive_new_attention_icon().await;
        let attention_icon = subscribed(attention_icon, "new_attention_icon", id)?;
        let overlay_icon = proxy.receive_new_overlay_icon().await;
        let overlay_icon = subscribed(overlay_icon, "new_overlay_icon", id)?;
        let tool_tip = subscribed(proxy.receive_new_tool_tip().await, "new_tool_tip", id)?;
        let menu = subscribed(proxy.receive_new_menu().await, "new_menu", id)?;
        Some(Self {
            attention_icon: signal(attention_icon),
            overlay_icon: signal(overlay_icon),
            tool_tip: signal(tool_tip),
            menu: signal(menu),
        })
    }
}

/// One stream of the events every signal stands for, in arrival order.
pub(super) fn sni_events(
    TitleIconStatusSignals {
        title,
        icon,
        status,
        theme_path,
    }: TitleIconStatusSignals,
    AttentionOverlayTipMenuSignals {
        attention_icon,
        overlay_icon,
        tool_tip,
        menu,
    }: AttentionOverlayTipMenuSignals,
) -> impl Stream<Item = SniEvent> + Unpin + Send {
    title
        .map(|()| SniEvent::Title)
        .merge(status.map(SniEvent::Status))
        .merge(icon.map(|()| SniEvent::Icon))
        .merge(theme_path.map(|()| SniEvent::ThemePath))
        .merge(attention_icon.map(|()| SniEvent::AttentionIcon))
        .merge(overlay_icon.map(|()| SniEvent::OverlayIcon))
        .merge(tool_tip.map(|()| SniEvent::ToolTip))
        .merge(menu.map(|()| SniEvent::Menu))
}

/// Keeps one tracked item up to date with its signals.
pub(super) struct ItemFollower {
    proxy: StatusNotifierItemProxy<'static>,
    tray: TrayItems,
    id: String,
}

impl ItemFollower {
    /// A follower of the item `id` of `tray`, whose signals `proxy` reads.
    pub(super) const fn new(
        proxy: StatusNotifierItemProxy<'static>,
        tray: TrayItems,
        id: String,
    ) -> Self {
        Self { proxy, tray, id }
    }

    /// Applies every event until the stream ends or the item is no longer tracked, then drops the
    /// item from the tray.
    async fn follow(self, events: impl Stream<Item = SniEvent> + Unpin + Send) {
        self.apply_all(events).await;
        log_terminated(&self.id);
        let id = SystrayId::new(&self.id);
        self.tray.remove_and_publish(&id).await;
    }

    async fn apply_all(&self, mut events: impl Stream<Item = SniEvent> + Unpin + Send) {
        // The condition does the work: it applies each event until one breaks.
        while let Some(event) = events.next().await
            && self.apply(event).await.is_continue()
        {}
    }

    /// Refetches what `event` announces into the tracked item and publishes it; breaks when the
    /// item is no longer tracked.
    async fn apply(&self, event: SniEvent) -> ControlFlow<()> {
        log_event(&event, &self.id);
        let current_item = {
            let lock = self.tray.items().read().await;
            lock.get(&SystrayId::new(&self.id)).cloned()
        };
        let Some(item) = current_item else {
            return ControlFlow::Break(());
        };
        let updated_item = event.apply(item, &self.proxy).await;
        let id = SystrayId::new(&self.id);
        self.tray.insert_and_publish(id, updated_item).await;
        ControlFlow::Continue(())
    }
}

/// Logs that the loop subscribed to an item, out of line to keep its caller under `cognitive_complexity`.
fn log_subscribed(id: &str) {
    tracing::debug!("Successfully subscribed to all SNI signals for {id}");
}

/// Logs an event received from an item, out of line to keep its caller under `cognitive_complexity`.
fn log_event(event: &SniEvent, id: &str) {
    tracing::trace!("Received SNI event {event:?} for systray item {id}");
}

/// Logs that an item loop ended, out of line to keep its caller under `cognitive_complexity`.
fn log_terminated(id: &str) {
    tracing::debug!("Systray item {id} loop terminated, cleaning up state");
}

/// The live subscriptions to every signal of one item, taken before its state is fetched so no
/// change in between is lost.
pub(super) struct ItemSignals {
    title_icon_status: TitleIconStatusSignals,
    attention_overlay_tip_menu: AttentionOverlayTipMenuSignals,
}

/// Subscribes to every signal of the item behind `proxy`; `None` after logging which one failed.
pub(super) async fn subscribe_signals(
    proxy: &StatusNotifierItemProxy<'static>,
    id: &str,
) -> Option<ItemSignals> {
    let title_icon_status = TitleIconStatusSignals::subscribe(proxy, id).await?;
    let attention_overlay_tip_menu = AttentionOverlayTipMenuSignals::subscribe(proxy, id).await?;
    log_subscribed(id);
    Some(ItemSignals {
        title_icon_status,
        attention_overlay_tip_menu,
    })
}

/// Spawns the task that applies `signals` to the tracked item `follower` stands for until it goes
/// away.
pub(super) fn run_signal_loop(follower: ItemFollower, signals: ItemSignals) {
    let ItemSignals {
        title_icon_status,
        attention_overlay_tip_menu,
    } = signals;
    tokio::spawn(follower.follow(sni_events(title_icon_status, attention_overlay_tip_menu)));
}
