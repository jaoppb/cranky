//! Who has the name: another daemon first, one that replaces Cranky, and a bus that goes away.

use super::client::{Client, NAME, Note};
use super::{Served, available};
use crate::cases::{Case, case};
use crate::sandbox::bus::{Bus, Policy, REUSABLE_PATH_VARIABLE_PREFIX};
use crate::support::{Context, Outcome, ensure, ensure_eq, within};
use cranky_events::state::notifications::NotificationsState;
use std::path::Path;
use zbus::fdo::RequestNameFlags;

/// The case that runs on a bus of its own, at an address it can start again.
pub(crate) const LOST_BUS_CASE: &str = "notify_names::losing_the_bus_keeps_the_list_and_reconnects";

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(notify_names::another_owner_is_waited_for),
        case!(notify_names::a_daemon_that_replaces_keeps_the_list_and_hands_the_name_back),
        case!(notify_names::losing_the_bus_keeps_the_list_and_reconnects),
    ]
}

fn unavailable(state: &NotificationsState) -> bool {
    !available(state)
}

async fn queued(client: &Client, count: usize) -> Outcome {
    within("the queue for the name", queue_reaches(client, count)).await?
}

async fn queue_reaches(client: &Client, count: usize) -> Outcome {
    while client.queued().await? != count {
        tokio::task::yield_now().await;
    }
    Ok(())
}

async fn another_owner_is_waited_for() -> Outcome {
    let other = Client::connect().await?;
    other
        .connection()
        .request_name_with_flags(NAME, RequestNameFlags::empty())
        .await
        .context("own the name first")?;
    let served = Served::start().await?;
    queued(&served.client, 2).await?;
    let owner = other.connection().unique_name().map(ToString::to_string);
    ensure_eq("the owner", &served.client.owner().await?, &owner)?;
    ensure(
        || unavailable(&served.hub.notifications_rx().borrow()),
        || "available without the name".to_owned(),
    )?;
    other
        .connection()
        .release_name(NAME)
        .await
        .context("let go")?;
    served.until("the name", available).await.map(|_| ())
}

/// A service that has the name and one entry.
async fn holding_one() -> Outcome<Served> {
    let served = Served::owning().await?;
    served.client.notify(Note::new("kept")).await?;
    served
        .until("the entry", |state| state.items().len() == 1)
        .await?;
    Ok(served)
}

/// Waits for `served` to lose the name, and fails unless it still lists its entry.
async fn keeps_the_list_without_the_name(served: &Served) -> Outcome {
    let lost = served.until("the name to be lost", unavailable).await?;
    ensure_eq("the list", &lost.items().len(), &1)
}

/// Waits for `served` to have the name again, with its entry.
async fn has_the_name_back(served: &Served) -> Outcome {
    let back = served.until("the name back", available).await?;
    ensure_eq("the list after", &back.items().len(), &1)
}

async fn a_daemon_that_replaces_keeps_the_list_and_hands_the_name_back() -> Outcome {
    let served = holding_one().await?;
    let other = Client::connect().await?;
    let flags = RequestNameFlags::REPLACE_EXISTING | RequestNameFlags::DO_NOT_QUEUE;
    other
        .connection()
        .request_name_with_flags(NAME, flags)
        .await
        .context("replace Cranky")?;
    keeps_the_list_without_the_name(&served).await?;
    // The bus put the replaced owner back in the queue.
    queued(&served.client, 2).await?;
    other
        .connection()
        .release_name(NAME)
        .await
        .context("let go")?;
    has_the_name_back(&served).await
}

/// The directory and the socket of the case's own bus, out of its session address.
fn own_bus() -> Outcome<std::path::PathBuf> {
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").context("the address")?;
    let path = address
        .strip_prefix(REUSABLE_PATH_VARIABLE_PREFIX)
        .context("the case has no bus of its own")?;
    Ok(Path::new(path).to_path_buf())
}

/// Kills `bus`, under `served`.
async fn lose(bus: &mut Bus, served: &Served) -> Outcome {
    bus.stop().await;
    keeps_the_list_without_the_name(served).await
}

async fn losing_the_bus_keeps_the_list_and_reconnects() -> Outcome {
    let socket = own_bus()?;
    let mut bus = Bus::start_at(&socket, Policy::Open).await?;
    let served = holding_one().await?;
    lose(&mut bus, &served).await?;
    let _bus = Bus::start_at(&socket, Policy::Open).await?;
    has_the_name_back(&served).await?;
    Client::connect().await?.until_owned().await
}
