//! Narrows a subscription that names a sender to the signals of the connection that owns it.
//!
//! The bus daemon applies a match rule's well-known sender, but the messages themselves carry
//! unique names, so every stream on a connection also sees what the other rules let through.
//! Each such stream therefore follows its name's owner and keeps only that owner's signals.
use std::pin::Pin;

use futures::Stream;
use ordered_stream::{OrderedStreamExt, join};
use tokio_stream::StreamExt;
use zbus::names::{BusName, UniqueName, WellKnownName};
use zbus::{Connection, MatchRule, Message, MessageStream};

use crate::ports::DbusConnectionError;

/// The messages a subscription receives, in the order the connection received them.
pub(super) type Messages = Pin<Box<dyn Stream<Item = zbus::Result<Message>> + Send>>;

/// A message of one of the two streams an owned subscription reads.
enum Incoming {
    OwnerChange(zbus::Result<Message>),
    Signal(zbus::Result<Message>),
}

/// The unique name that owns the subscribed name now, `None` while nobody does.
struct Owner(Option<String>);

impl Owner {
    /// The signal to forward: one its owner sent. An owner change is recorded instead.
    fn admit(&mut self, incoming: Incoming) -> Option<zbus::Result<Message>> {
        match incoming {
            Incoming::OwnerChange(change) => {
                self.follow(&change.ok()?);
                None
            }
            Incoming::Signal(signal) => {
                let message = signal.ok()?;
                self.sent(&message).then_some(Ok(message))
            }
        }
    }

    fn follow(&mut self, change: &Message) {
        if let Ok((_, _, owner)) = change.body().deserialize::<(String, String, String)>() {
            self.0 = Some(owner).filter(|name| !name.is_empty());
        }
    }

    fn sent(&self, message: &Message) -> bool {
        let header = message.header();
        header.sender().map(UniqueName::as_str) == self.0.as_deref()
    }
}

/// Opens the stream of the messages `conn` receives that match `rule`, from its sender only.
pub(super) async fn open_messages(
    rule: MatchRule<'_>,
    conn: &Connection,
) -> Result<Messages, DbusConnectionError> {
    let Some(BusName::WellKnown(name)) = rule.sender() else {
        // A unique sender, or none, is matched as it is.
        return Ok(Box::pin(open_stream(rule, conn).await?));
    };
    let name = name.to_owned();
    open_owned(rule, conn, &name).await
}

/// The signals of `rule` sent by whoever owns `name` when each of them arrives.
async fn open_owned(
    rule: MatchRule<'_>,
    conn: &Connection,
    name: &WellKnownName<'_>,
) -> Result<Messages, DbusConnectionError> {
    // Watched before the owner is asked for, so no change falls in between.
    let changes = open_stream(owner_change_rule(name)?, conn).await?;
    let signals = open_stream(rule, conn).await?;
    let mut owner = Owner(current_owner(conn, name).await);
    let merged = join(
        OrderedStreamExt::map(changes, Incoming::OwnerChange),
        OrderedStreamExt::map(signals, Incoming::Signal),
    );
    let admitted =
        OrderedStreamExt::into_stream(merged).filter_map(move |incoming| owner.admit(incoming));
    Ok(Box::pin(admitted))
}

/// Opens the stream of the messages `conn` receives that match `rule`, whoever sent them.
pub(super) async fn open_stream(
    rule: MatchRule<'_>,
    conn: &Connection,
) -> Result<MessageStream, DbusConnectionError> {
    MessageStream::for_match_rule(rule, conn, None)
        .await
        .map_err(|error| failed(&error))
}

/// Matches the bus daemon's `NameOwnerChanged` signals about `name`.
fn owner_change_rule<'name>(
    name: &'name WellKnownName<'_>,
) -> Result<MatchRule<'name>, DbusConnectionError> {
    MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")
        .path("/org/freedesktop/DBus")
        .interface("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .add_arg(name.as_str())
        .build()
        .map_err(|error| failed(&error))
}

/// The unique name that owns `name`, `None` when nobody does.
async fn current_owner(conn: &Connection, name: &WellKnownName<'_>) -> Option<String> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &name,
        )
        .await
        .ok()?;
    reply.body().deserialize().ok()
}

fn failed(error: &zbus::Error) -> DbusConnectionError {
    DbusConnectionError::SubscriptionFailed(error.to_string())
}
