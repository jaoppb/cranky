//! Host mode: a tray that cannot claim the watcher name shows the items of the process that owns
//! it. The owner is a fake that, like Waybar or Plasma, allows no replacement.

use super::foreign::ForeignWatcher;
use super::item::ItemService;
use super::tray;
use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq, within};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_events::state::systray::SystrayId;
use cranky_systray::adapters::SniAdapter;
use std::sync::Arc;
use std::time::Duration;

/// How long the tray gets to re-publish an item it should have stopped following.
const SETTLE: Duration = Duration::from_millis(500);

pub(super) fn cases() -> Vec<Case> {
    vec![
        case!(host::shows_the_items_of_a_foreign_owner),
        case!(host::registers_a_host_on_a_foreign_owner),
        case!(host::follows_an_item_registered_later),
        case!(host::drops_an_item_the_owner_unregistered),
        case!(host::skips_entries_it_cannot_track),
        case!(host::stops_following_an_item_the_owner_unregistered),
    ]
}

/// A foreign owner listing `items`, and a tray that started next to it.
async fn beside_owner(items: Vec<String>) -> Outcome<Beside> {
    tray::watcher_name_free().await?;
    let foreign = ForeignWatcher::start(items).await?;
    let hub = Arc::new(SignalHub::new(Config::default()));
    let adapter = tray::started(&hub).await?;
    Ok(Beside {
        foreign,
        hub,
        _adapter: adapter,
    })
}

/// The tray and its foreign neighbour; the tray stops following when the last clone of the adapter is dropped.
struct Beside {
    foreign: ForeignWatcher,
    hub: Arc<SignalHub>,
    _adapter: SniAdapter,
}

/// Waits until the tray tracks the item `id`.
async fn tracks(hub: &SignalHub, id: &SystrayId) -> Outcome {
    let mut state = hub.systray_rx();
    within(
        "the tray to track the item",
        state.wait_for(|state| state.items().contains_key(id)),
    )
    .await?
    .map(|_| ())
    .context("systray state channel")
}

/// Waits until the tray no longer tracks the item `id`.
async fn drops(hub: &SignalHub, id: &SystrayId) -> Outcome {
    let mut state = hub.systray_rx();
    within(
        "the tray to drop the item",
        state.wait_for(|state| !state.items().contains_key(id)),
    )
    .await?
    .map(|_| ())
    .context("systray state channel")
}

async fn shows_the_items_of_a_foreign_owner() -> Outcome {
    let item = ItemService::start().await?;
    let entry = item.tray_id()?;
    let beside = beside_owner(vec![entry.clone()]).await?;
    tracks(&beside.hub, &SystrayId::new(entry)).await?;
    let owns = beside.foreign.owns_the_name().await?;
    ensure(
        || owns,
        || "the foreign owner lost the watcher name".to_string(),
    )
}

async fn registers_a_host_on_a_foreign_owner() -> Outcome {
    let mut beside = beside_owner(Vec::new()).await?;
    let host = within("a host to register", beside.foreign.next_host()).await??;
    let expected = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    ensure_eq("registered host", &host, &expected)
}

async fn follows_an_item_registered_later() -> Outcome {
    let item = ItemService::start().await?;
    let entry = item.tray_id()?;
    let mut beside = beside_owner(Vec::new()).await?;
    // Once the host registered, it has subscribed to the owner's signals.
    within("a host to register", beside.foreign.next_host()).await??;
    beside.foreign.announce(&entry).await?;
    tracks(&beside.hub, &SystrayId::new(entry)).await
}

async fn drops_an_item_the_owner_unregistered() -> Outcome {
    let item = ItemService::start().await?;
    let entry = item.tray_id()?;
    let id = SystrayId::new(entry.clone());
    let beside = beside_owner(vec![entry.clone()]).await?;
    tracks(&beside.hub, &id).await?;
    beside.foreign.withdraw(&entry).await?;
    drops(&beside.hub, &id).await
}

/// A malformed entry and one on a bus name nobody owns do not stop the entries after them.
async fn skips_entries_it_cannot_track() -> Outcome {
    let item = ItemService::start().await?;
    let entry = item.tray_id()?;
    let listed = vec![
        String::new(),
        ":1.99999/StatusNotifierItem".to_string(),
        entry.clone(),
    ];
    let beside = beside_owner(listed).await?;
    tracks(&beside.hub, &SystrayId::new(entry)).await
}

/// An item whose owner unregistered it, and which then signals, is not tracked again: its follower
/// stops at the first signal that finds the item gone.
async fn stops_following_an_item_the_owner_unregistered() -> Outcome {
    let item = ItemService::start().await?;
    let entry = item.tray_id()?;
    let id = SystrayId::new(entry.clone());
    let beside = beside_owner(vec![entry.clone()]).await?;
    tracks(&beside.hub, &id).await?;
    beside.foreign.withdraw(&entry).await?;
    drops(&beside.hub, &id).await?;
    item.retitle("Renamed").await?;
    tokio::time::sleep(SETTLE).await;
    let state = beside.hub.systray_rx();
    let tracked = state.borrow().items().contains_key(&id);
    ensure(
        || !tracked,
        || "a signal from an unregistered item put it back in the tray".to_string(),
    )
}
