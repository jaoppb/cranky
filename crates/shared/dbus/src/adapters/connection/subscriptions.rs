//! The subscriptions of the zbus connection adapter: the match rules that select the signals,
//! the decoding of the messages they receive, and the streams that forward the decoded items.
use std::collections::HashMap;
use std::pin::Pin;

use futures::Stream;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use zbus::Connection;

use crate::domain::{
    BusObject, BusType, DBusSubscription, DBusValue, Destination, Interface, Member,
    NameChangedStream, NameOwnerChanged, Path, PropertiesMap, PropertyChangedStream, PropertyName,
    SignalStream,
};
use crate::ports::DbusConnectionError;

use super::adapter::{Connected, ZbusConnectionAdapter};
use super::methods::{parse_body, parse_value};

impl ZbusConnectionAdapter<Connected> {
    pub(crate) async fn subscribe_properties_changed_impl(
        &self,
        object: &BusObject,
    ) -> Result<PropertyChangedStream, DbusConnectionError> {
        let conn = self.get_conn(object.bus())?.clone();
        let rule = properties_changed_rule(object)?;
        let stream = open_message_stream(rule, &conn).await?;
        Ok(forward_messages(stream, decode_properties_changed))
    }

    pub(crate) async fn subscribe_name_changes_impl(
        &self,
        bus: BusType,
    ) -> Result<NameChangedStream, DbusConnectionError> {
        let conn = self.get_conn(bus)?.clone();
        let rule = name_owner_changed_rule()?;
        let stream = open_message_stream(rule, &conn).await?;
        Ok(forward_messages(stream, decode_name_owner_changed))
    }

    pub(crate) async fn subscribe_signal_impl(
        &self,
        sub: DBusSubscription,
    ) -> Result<SignalStream, DbusConnectionError> {
        let conn = self.get_conn(sub.bus())?.clone();
        let rule = signal_rule(&sub)?;
        let stream = open_message_stream(rule, &conn).await?;
        Ok(forward_messages(stream, decode_signal))
    }
}

/// Opens the stream of the messages `conn` receives that match `rule`.
async fn open_message_stream(
    rule: zbus::MatchRule<'_>,
    conn: &Connection,
) -> Result<zbus::MessageStream, DbusConnectionError> {
    zbus::MessageStream::for_match_rule(rule, conn, None)
        .await
        .map_err(|error| DbusConnectionError::SubscriptionFailed(error.to_string()))
}

/// Forwards every message of `stream` that `decode` understands to the returned stream, from a
/// spawned task that skips unreadable messages and stops once the returned stream is dropped.
fn forward_messages<T, D>(
    stream: zbus::MessageStream,
    decode: D,
) -> Pin<Box<dyn Stream<Item = T> + Send + Sync>>
where
    T: Send + 'static,
    D: Fn(&zbus::Message) -> Option<T> + Send + 'static,
{
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(send_decoded(stream, decode, tx));
    Box::pin(tokio_stream::wrappers::UnboundedReceiverStream::new(rx))
}

/// Sends `tx` every message of `stream` that `decode` understands, skipping unreadable ones,
/// until `stream` ends or the receiver of `tx` is dropped.
async fn send_decoded<T, D>(
    mut stream: zbus::MessageStream,
    decode: D,
    tx: mpsc::UnboundedSender<T>,
) where
    D: Fn(&zbus::Message) -> Option<T>,
{
    while let Some(msg_result) = stream.next().await {
        if let Ok(msg) = msg_result
            && let Some(item) = decode(&msg)
            && tx.send(item).is_err()
        {
            break;
        }
    }
}

/// The interface and changed properties of a `PropertiesChanged` signal, or `None` when its body
/// is not one.
fn decode_properties_changed(msg: &zbus::Message) -> Option<(Interface, PropertiesMap)> {
    let body = msg.body();
    let (iface, changed, _invalidated) = body
        .deserialize::<(String, HashMap<String, zbus::Variant<'_>>, Vec<String>)>()
        .ok()?;
    let map = changed
        .into_iter()
        .map(|(key, value)| (PropertyName::new(key), parse_value(&value)))
        .collect();
    Some((Interface::new(iface), PropertiesMap::new(map)))
}

/// The name and its old and new owners from a `NameOwnerChanged` signal, or `None` when its body
/// is not one.
fn decode_name_owner_changed(msg: &zbus::Message) -> Option<NameOwnerChanged> {
    let (name, old_owner, new_owner) = msg.body().deserialize::<(String, String, String)>().ok()?;
    let event = NameOwnerChanged::new(Destination::new(name), owner(old_owner), owner(new_owner));
    Some(event)
}

/// The owner `name` stands for, or `None` for the empty name that means no owner.
fn owner(name: String) -> Option<Destination> {
    if name.is_empty() {
        None
    } else {
        Some(Destination::new(name))
    }
}

/// The path, member and parsed body of a signal, or `None` when its body cannot be decoded, which
/// is logged.
fn decode_signal(msg: &zbus::Message) -> Option<(Path, Member, DBusValue)> {
    let header = msg.header();
    let path = header.path().map_or_else(
        || Path::new(""),
        |object_path| Path::new(object_path.as_str()),
    );
    let member = header.member().map_or_else(
        || Member::new(""),
        |member_name| Member::new(member_name.as_str()),
    );
    let body = msg.body();
    match parse_body(&body) {
        Ok(value) => Some((path, member, value)),
        Err(error) => {
            let reason = format!(
                "its body of signature {} cannot be decoded: {error}",
                body.signature()
            );
            log_undecodable_signal(&path, &member, &reason);
            None
        }
    }
}

/// Logs at `warn` that the signal `member` of `path` was dropped, for `reason`; it is out of line
/// to keep its caller under `cognitive_complexity`.
fn log_undecodable_signal(path: &Path, member: &Member, reason: &str) {
    tracing::warn!(
        target: "cranky::dbus",
        "Dropped the signal {member:?} of {path:?}: {reason}"
    );
}

/// Matches the `PropertiesChanged` signals `object` sends.
fn properties_changed_rule(object: &BusObject) -> Result<zbus::MatchRule<'_>, DbusConnectionError> {
    let sender =
        zbus::names::BusName::try_from(object.destination().as_str()).map_err(|error| {
            DbusConnectionError::SubscriptionFailed(format!("Invalid sender: {error}"))
        })?;
    let path = zbus::ObjectPath::try_from(object.path().as_str()).map_err(|error| {
        DbusConnectionError::SubscriptionFailed(format!("Invalid path: {error}"))
    })?;
    zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(sender)
        .path(path)
        .interface("org.freedesktop.DBus.Properties")
        .member("PropertiesChanged")
        .build()
        .map_err(|error| DbusConnectionError::SubscriptionFailed(error.to_string()))
}

/// Matches the bus daemon's `NameOwnerChanged` signals.
fn name_owner_changed_rule() -> Result<zbus::MatchRule<'static>, DbusConnectionError> {
    zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender("org.freedesktop.DBus")
        .path("/org/freedesktop/DBus")
        .interface("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .build()
        .map_err(|error| DbusConnectionError::SubscriptionFailed(error.to_string()))
}

/// Matches the signals `sub` names, narrowed by each of its parts that is set.
fn signal_rule(sub: &DBusSubscription) -> Result<zbus::MatchRule<'_>, DbusConnectionError> {
    let mut rule_builder = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal);

    if let Some(dest) = sub.destination() {
        rule_builder = rule_builder.sender(dest.as_str());
    }
    if let Some(path) = sub.path() {
        rule_builder = rule_builder.path(path.as_str());
    }
    if let Some(iface) = sub.interface() {
        rule_builder = rule_builder.interface(iface.as_str());
    }
    if let Some(member) = sub.member() {
        rule_builder = rule_builder.member(member.as_str());
    }

    rule_builder
        .build()
        .map_err(|error| DbusConnectionError::SubscriptionFailed(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::log_undecodable_signal;
    use crate::domain::{Member, Path};

    #[test]
    fn an_undecodable_signal_is_logged_with_where_it_came_from_and_why() {
        let logs = cranky_test_utils::capture_logs(|| {
            log_undecodable_signal(
                &Path::new("/a"),
                &Member::new("Pinged"),
                "its body of signature s cannot be decoded: incorrect type",
            );
        });
        assert!(logs.contains("WARN"), "{logs}");
        assert!(logs.contains("Pinged"), "{logs}");
        assert!(logs.contains("/a"), "{logs}");
        assert!(logs.contains("signature s cannot be decoded"), "{logs}");
    }
}
