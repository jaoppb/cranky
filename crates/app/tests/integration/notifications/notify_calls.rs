//! What an app and a module see of the service: the calls, the signal and the published state.

use super::Served;
use super::client::{Client, NAME, Note};
use crate::cases::{Case, case};
use crate::support::{Context, Failure, Outcome, ensure, ensure_eq};
use cranky_events::state::notifications::{
    DoNotDisturb, Invocation, NotificationItem, NotificationRequest, NotificationsState,
};
use std::time::{Duration, Instant};
use zbus::{Structure, Variant};

/// The least time between two publishings of the service.
const WINDOW: Duration = Duration::from_millis(50);

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(notify_calls::notify_shows_an_entry_and_replaces_id_replaces_it),
        case!(notify_calls::close_notification_gives_reason_3_and_fails_for_an_unknown_id),
        case!(notify_calls::each_tag_hint_leaves_one_entry),
        case!(notify_calls::image_data_reaches_the_state_and_goes_with_its_entry),
        case!(notify_calls::a_value_reaches_the_state_and_a_repeat_is_counted),
        case!(notify_calls::requests_change_the_state_and_a_dismiss_gives_reason_2),
        case!(notify_calls::a_transient_notification_runs_out_with_reason_1),
        case!(notify_calls::an_invoke_tells_the_action_and_then_closes),
        case!(notify_calls::an_unknown_action_is_ignored),
        case!(notify_calls::a_resident_entry_stays_after_its_action),
        case!(notify_calls::capabilities_information_and_introspection_answer),
        case!(notify_calls::a_thousand_calls_publish_at_most_once_per_window),
    ]
}

fn entries(state: &NotificationsState) -> Vec<(u32, &str)> {
    let items = state.items().iter();
    items.map(|item| (item.id(), item.summary())).collect()
}

async fn holding(served: &Served, count: usize) -> Outcome<NotificationsState> {
    served
        .until("the entries", |state| state.items().len() == count)
        .await
}

async fn notify_shows_an_entry_and_replaces_id_replaces_it() -> Outcome {
    let served = Served::owning().await?;
    let id = served.client.notify(Note::new("first")).await?;
    let shown = holding(&served, 1).await?;
    ensure_eq("the entry", &entries(&shown), &vec![(id, "first")])?;
    let second = Note::new("second").replacing(id);
    ensure_eq("the id", &served.client.notify(second).await?, &id)?;
    let replaced = served
        .until("the new text", |state| entries(state) == [(id, "second")])
        .await?;
    ensure_eq("the entries", &replaced.items().len(), &1)
}

/// The pixels of one red dot, as `image-data` carries them.
fn red_dot() -> Variant<'static> {
    let data = vec![255_u8, 0, 0];
    Variant::from(Structure::from((
        1_i32, 1_i32, 3_i32, false, 8_i32, 3_i32, data,
    )))
}

async fn image_data_reaches_the_state_and_goes_with_its_entry() -> Outcome {
    let served = Served::owning().await?;
    let note = Note::new("seen").hinted("image-data", red_dot());
    let id = served.client.notify(note).await?;
    let shown = holding(&served, 1).await?;
    let image = shown.items().first().and_then(NotificationItem::image);
    let image = image.context("the entry has no image")?;
    ensure(
        || image.starts_with("notification:"),
        || "the source is not opaque".to_owned(),
    )?;
    ensure_eq("the pictures held", &served.shelf.len(), &1)?;
    served.client.close(id).await.context("close")?;
    holding(&served, 0).await?;
    ensure_eq("the pictures held", &served.shelf.len(), &0)
}

/// Fails unless `outcome` is the specification's error for a close of nothing.
fn ensure_failed(outcome: zbus::Result<zbus::Message>) -> Outcome {
    let Err(zbus::Error::FDO(error)) = outcome else {
        return Err(Failure::new(format!(
            "the close of a closed id: {outcome:?}"
        )));
    };
    let expected = zbus::fdo::Error::Failed(String::new());
    ensure_eq("the error", &*error, &expected)
}

async fn close_notification_gives_reason_3_and_fails_for_an_unknown_id() -> Outcome {
    let mut served = Served::owning().await?;
    let id = served.client.notify(Note::new("first")).await?;
    served.client.close(id).await.context("close")?;
    ensure_eq("the signal", &served.client.closed().await?, &(id, 3))?;
    holding(&served, 0).await?;
    closes_nothing(&mut served, id).await
}

/// Fails unless the close of `id`, which is not open, is an error that sends no signal.
async fn closes_nothing(served: &mut Served, id: u32) -> Outcome {
    ensure_failed(served.client.close(id).await)?;
    // The next signal is the next close's, so the failed one sent none.
    let next = served.client.notify(Note::new("next")).await?;
    served.client.close(next).await.context("close")?;
    ensure_eq(
        "no signal between",
        &served.client.closed().await?,
        &(next, 3),
    )
}

/// One entry, holding the second text, is left of two notifications tagged by `hint`.
async fn one_entry_of_two(served: &Served, hint: &str) -> Outcome {
    let tagged = |summary| Note::new(summary).hinted(hint, "volume");
    let first = served.client.notify(tagged("low")).await?;
    let second = served.client.notify(tagged("high")).await?;
    ensure_eq("the id", &second, &first)?;
    served
        .until("one entry", |state| entries(state) == [(first, "high")])
        .await?;
    served.client.close(first).await.context("close")?;
    holding(served, 0).await.map(|_| ())
}

async fn each_tag_hint_leaves_one_entry() -> Outcome {
    let served = Served::owning().await?;
    one_entry_of_two(&served, "x-canonical-private-synchronous").await?;
    one_entry_of_two(&served, "x-dunst-stack-tag").await
}

async fn a_value_reaches_the_state_and_a_repeat_is_counted() -> Outcome {
    let served = Served::owning().await?;
    let note = || Note::new("copy").hinted("value", 40_i32);
    let first = served.client.notify(note()).await?;
    let second = served.client.notify(note()).await?;
    ensure_eq("the id of the repeat", &second, &first)?;
    let counted = |state: &NotificationsState| {
        let items = state.items();
        items.len() == 1 && items.iter().all(|item| item.count() == 2)
    };
    let state = served.until("a count of 2", counted).await?;
    let value = state.items().first().and_then(NotificationItem::value);
    ensure_eq("the value", &value, &Some(40))
}

/// A dismiss and then a clear each close an entry with reason 2.
async fn dismissed_and_cleared(served: &mut Served) -> Outcome {
    let first = served.client.notify(Note::new("first")).await?;
    let second = served.client.notify(Note::new("second")).await?;
    holding(served, 2).await?;
    served
        .hub
        .request_notifications(NotificationRequest::Dismiss(first));
    ensure_eq("the dismiss", &served.client.closed().await?, &(first, 2))?;
    served.hub.request_notifications(NotificationRequest::Clear);
    ensure_eq("the clear", &served.client.closed().await?, &(second, 2))?;
    holding(served, 0).await.map(|_| ())
}

async fn requests_change_the_state_and_a_dismiss_gives_reason_2() -> Outcome {
    let mut served = Served::owning().await?;
    dismissed_and_cleared(&mut served).await?;
    served.client.notify(Note::new("unseen")).await?;
    served
        .until("one unread", |state| state.unread() == 1)
        .await?;
    served
        .hub
        .request_notifications(NotificationRequest::MarkRead);
    served
        .until("none unread", |state| state.unread() == 0)
        .await?;
    served
        .hub
        .request_notifications(NotificationRequest::SetDnd(DoNotDisturb::Active));
    let active = |state: &NotificationsState| state.dnd() == DoNotDisturb::Active;
    served.until("do not disturb", active).await.map(|_| ())
}

async fn a_transient_notification_runs_out_with_reason_1() -> Outcome {
    let mut served = Served::owning().await?;
    let note = Note::new("brief").hinted("transient", true).lasting(1000);
    let id = served.client.notify(note).await?;
    ensure_eq("the signal", &served.client.closed().await?, &(id, 1))
}

fn invoke(served: &Served, id: u32, key: &str) {
    let invocation = Invocation::new(id, key.to_owned());
    served
        .hub
        .request_notifications(NotificationRequest::Invoke(invocation));
}

/// Runs `reply` on `id` and fails unless that is the next action told.
async fn replied(served: &mut Served, id: u32) -> Outcome {
    invoke(served, id, "reply");
    let told = served.client.invoked().await?;
    ensure_eq("the action", &told, &(id, "reply".to_owned()))
}

async fn an_invoke_tells_the_action_and_then_closes() -> Outcome {
    let mut served = Served::owning().await?;
    let note = Note::new("offer").offering(&["reply"]);
    let id = served.client.notify(note).await?;
    holding(&served, 1).await?;
    replied(&mut served, id).await?;
    ensure_eq("the close", &served.client.closed().await?, &(id, 2))?;
    holding(&served, 0).await.map(|_| ())
}

async fn an_unknown_action_is_ignored() -> Outcome {
    let mut served = Served::owning().await?;
    let note = Note::new("offer").offering(&["reply"]);
    let id = served.client.notify(note).await?;
    holding(&served, 1).await?;
    invoke(&served, id, "open");
    invoke(&served, id.saturating_add(1), "reply");
    // The first action heard is the known one, so the two before it told nothing.
    replied(&mut served, id).await?;
    ensure_eq("the close", &served.client.closed().await?, &(id, 2))
}

async fn a_resident_entry_stays_after_its_action() -> Outcome {
    let mut served = Served::owning().await?;
    let note = Note::new("player").offering(&["reply"]);
    let id = served.client.notify(note.hinted("resident", true)).await?;
    holding(&served, 1).await?;
    replied(&mut served, id).await?;
    replied(&mut served, id).await?;
    holding(&served, 1).await.map(|_| ())
}

/// The strings `member` of the daemon answers with.
async fn strings(client: &Client, member: &str) -> Outcome<zbus::Message> {
    client.call(member, &()).await.context(member)
}

/// The introspection of the daemon's object.
async fn introspection(client: &Client) -> Outcome<String> {
    let reply = client
        .connection()
        .call_method(
            Some(NAME),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.DBus.Introspectable"),
            "Introspect",
            &(),
        )
        .await
        .context("Introspect")?;
    reply.body().deserialize().context("read the XML")
}

/// How many `in` arguments `Notify` takes in `xml`.
fn arguments_of_notify(xml: &str) -> usize {
    let after = xml.split_once("<method name=\"Notify\">");
    let body = after.and_then(|(_, rest)| rest.split_once("</method>"));
    body.map_or(0, |(body, _)| body.matches("direction=\"in\"").count())
}

/// What `GetCapabilities` answers, in order.
const CAPABILITIES: [&str; 6] = [
    "actions",
    "body",
    "icon-static",
    "persistence",
    "x-canonical-private-synchronous",
    "x-dunst-stack-tag",
];

async fn capabilities_information_and_introspection_answer() -> Outcome {
    let served = Served::owning().await?;
    let capabilities = strings(&served.client, "GetCapabilities").await?;
    let capabilities: Vec<String> = capabilities.body().deserialize().context("read them")?;
    ensure_eq(
        "capabilities",
        &capabilities,
        &CAPABILITIES.map(String::from).to_vec(),
    )?;
    let information = strings(&served.client, "GetServerInformation").await?;
    let information: (String, String, String, String) =
        information.body().deserialize().context("read it")?;
    let version = env!("CARGO_PKG_VERSION").to_owned();
    let cranky = || "cranky".to_owned();
    let expected = (cranky(), cranky(), version, "1.2".to_owned());
    ensure_eq("information", &information, &expected)?;
    introspects(&served.client).await
}

/// Fails unless the introspection declares `Notify` and `ActionInvoked`.
async fn introspects(client: &Client) -> Outcome {
    let xml = introspection(client).await?;
    ensure_eq("arguments of Notify", &arguments_of_notify(&xml), &8)?;
    let declared = xml.contains("<signal name=\"ActionInvoked\">");
    ensure(|| declared, || format!("no ActionInvoked in {xml}"))
}

/// Sends a thousand different notifications, one after the other.
async fn flood(client: &Client) -> Outcome {
    for number in 0..1000 {
        let summary = number.to_string();
        client.notify(Note::new(&summary)).await?;
    }
    Ok(())
}

/// Counts the changes of the state of `served` while `work` runs.
async fn changes_during(served: &Served, work: impl Future<Output = Outcome>) -> Outcome<u128> {
    let mut states = served.hub.notifications_rx();
    let mut changes = 0_u128;
    let mut work = std::pin::pin!(work);
    loop {
        tokio::select! {
            outcome = &mut work => return outcome.map(|()| changes),
            Ok(()) = states.changed() => changes = changes.saturating_add(1),
        }
    }
}

async fn a_thousand_calls_publish_at_most_once_per_window() -> Outcome {
    let served = Served::owning().await?;
    let started = Instant::now();
    let changes = changes_during(&served, flood(&served.client)).await?;
    let last = |state: &NotificationsState| {
        state
            .items()
            .first()
            .is_some_and(|item| item.summary() == "999")
    };
    let state = served.until("the last one", last).await?;
    ensure_eq("the entries kept", &state.items().len(), &50)?;
    let windows = started
        .elapsed()
        .as_millis()
        .checked_div(WINDOW.as_millis());
    let most = windows.unwrap_or_default().saturating_add(2);
    ensure(
        || changes <= most,
        || format!("{changes} changes, more than {most}"),
    )
}
