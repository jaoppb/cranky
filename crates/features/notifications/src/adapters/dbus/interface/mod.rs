//! `org.freedesktop.Notifications`, written by hand: the macro cannot take the eight arguments of
//! `Notify` under the lint rules, and one tuple argument would introspect as one struct.
use std::collections::HashMap;
use std::fmt::Write;

use async_trait::async_trait;
use tokio::sync::mpsc;
use zbus::message::{Header, Message};
use zbus::names::{InterfaceName, MemberName};
use zbus::object_server::{DispatchResult, Interface, SignalEmitter};
use zbus::{BoxDBusError, Connection, ObjectServer, OwnedVariant, Variant, fdo};

use super::{NAME, hints};
use crate::adapters::pictures::{PictureLoader, Sources};
use crate::domain::incoming::Incoming;
use crate::ports::{Arrival, BusEvent, CloseAnswer, CloseAsked};

/// What `GetCapabilities` answers: only what Cranky carries out.
const CAPABILITIES: [&str; 6] = [
    "actions",
    "body",
    "icon-static",
    "persistence",
    hints::TAG_HINTS[0],
    hints::TAG_HINTS[1],
];

/// What `GetServerInformation` answers: name, vendor, version and specification version.
const INFORMATION: (&str, &str, &str, &str) =
    ("cranky", "cranky", env!("CARGO_PKG_VERSION"), "1.2");

/// A method of the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Method {
    Notify,
    CloseNotification,
    GetCapabilities,
    GetServerInformation,
}

/// Every method, as both the introspection and the dispatch know them.
const METHODS: [Method; 4] = [
    Method::Notify,
    Method::CloseNotification,
    Method::GetCapabilities,
    Method::GetServerInformation,
];

/// A signal of the interface: its name, then each argument's name and type.
type Signal = (&'static str, [(&'static str, &'static str); 2]);

/// Every signal, as the introspection declares them.
const SIGNALS: [Signal; 3] = [
    ("NotificationClosed", [("id", "u"), ("reason", "u")]),
    ("ActionInvoked", [("id", "u"), ("action_key", "s")]),
    ("ActivationToken", [("id", "u"), ("activation_token", "s")]),
];

/// An argument of a member: its name, type and, for a method, direction.
type Argument = (&'static str, &'static str, &'static str);

impl Method {
    const fn name(self) -> &'static str {
        match self {
            Self::Notify => "Notify",
            Self::CloseNotification => "CloseNotification",
            Self::GetCapabilities => "GetCapabilities",
            Self::GetServerInformation => "GetServerInformation",
        }
    }

    const fn arguments(self) -> &'static [Argument] {
        match self {
            Self::Notify => &[
                ("app_name", "s", "in"),
                ("replaces_id", "u", "in"),
                ("app_icon", "s", "in"),
                ("summary", "s", "in"),
                ("body", "s", "in"),
                ("actions", "as", "in"),
                ("hints", "a{sv}", "in"),
                ("expire_timeout", "i", "in"),
                ("id", "u", "out"),
            ],
            Self::CloseNotification => &[("id", "u", "in")],
            Self::GetCapabilities => &[("capabilities", "as", "out")],
            Self::GetServerInformation => &[
                ("name", "s", "out"),
                ("vendor", "s", "out"),
                ("version", "s", "out"),
                ("spec_version", "s", "out"),
            ],
        }
    }

    fn named(name: &str) -> Option<Self> {
        METHODS.into_iter().find(|method| method.name() == name)
    }
}

/// The arguments of `Notify`, as they come.
type Notification = (
    String,
    u32,
    String,
    String,
    String,
    Vec<String>,
    HashMap<String, hints::Hint>,
    i32,
);

/// The object served to the apps; it only passes what they ask on to the service.
#[derive(Debug)]
pub(super) struct Notifications {
    events: mpsc::Sender<BusEvent>,
    pictures: PictureLoader,
}

impl Notifications {
    pub(super) const fn new(events: mpsc::Sender<BusEvent>, pictures: PictureLoader) -> Self {
        Self { events, pictures }
    }

    async fn notify(&self, message: &Message) -> Result<u32, fdo::Error> {
        let (incoming, sources) = received(message)?;
        // Loaded before the service hears of it, so it shows complete and in order.
        let pictures = self.pictures.load(sources).await;
        let (arrival, answered) = Arrival::new(incoming.with_pictures(pictures));
        self.pass(BusEvent::Arrived(arrival)).await?;
        answered.await.map_err(gone)
    }

    async fn close(&self, message: &Message) -> Result<(), fdo::Error> {
        let (asked, answered) = CloseAsked::new(arguments(message)?);
        self.pass(BusEvent::CloseAsked(asked)).await?;
        match answered.await.map_err(gone)? {
            CloseAnswer::Found => Ok(()),
            // The specification asks for an error with an empty message.
            CloseAnswer::NotFound => Err(fdo::Error::Failed(String::new())),
        }
    }

    async fn pass(&self, event: BusEvent) -> Result<(), fdo::Error> {
        self.events.send(event).await.map_err(gone)
    }
}

/// The arguments of a call; the error says nothing of what was sent.
fn arguments<T>(message: &Message) -> Result<T, fdo::Error>
where
    T: for<'body> serde::Deserialize<'body> + zbus::Type,
{
    message
        .body()
        .deserialize()
        .map_err(|_| fdo::Error::InvalidArgs("the arguments do not match the signature".to_owned()))
}

fn gone<E>(_error: E) -> fdo::Error {
    fdo::Error::Failed("the notification service is stopping".to_owned())
}

/// What the arguments of `Notify` say: the notification, and where its pictures may come from.
fn received(message: &Message) -> Result<(Incoming, Sources), fdo::Error> {
    let sent: Notification = arguments(message)?;
    let (app, replaces_id, icon, summary, body, actions, mut sent_hints, expire_timeout) = sent;
    let incoming = Incoming::new((&app, &summary, &body))
        .with_replaces_id(replaces_id)
        .with_actions(actions)
        .with_expire_timeout(expire_timeout);
    let incoming = hints::applied(incoming, &sent_hints);
    Ok((incoming, hints::sources(&icon, &mut sent_hints)))
}

fn write_method(writer: &mut dyn Write, level: usize, method: Method) -> std::fmt::Result {
    writeln!(writer, "{:level$}<method name=\"{}\">", "", method.name())?;
    let inner = level.saturating_add(2);
    for (name, signature, direction) in method.arguments() {
        writeln!(
            writer,
            "{:inner$}<arg name=\"{name}\" type=\"{signature}\" direction=\"{direction}\"/>",
            ""
        )?;
    }
    writeln!(writer, "{:level$}</method>", "")
}

fn write_interface(writer: &mut dyn Write, level: usize) -> std::fmt::Result {
    writeln!(writer, "{:level$}<interface name=\"{NAME}\">", "")?;
    let inner = level.saturating_add(2);
    for method in METHODS {
        write_method(writer, inner, method)?;
    }
    for signal in SIGNALS {
        write_signal(writer, inner, signal)?;
    }
    writeln!(writer, "{:level$}</interface>", "")
}

fn write_signal(
    writer: &mut dyn Write,
    level: usize,
    (name, arguments): Signal,
) -> std::fmt::Result {
    writeln!(writer, "{:level$}<signal name=\"{name}\">", "")?;
    let inner = level.saturating_add(2);
    for (argument, signature) in arguments {
        writeln!(
            writer,
            "{:inner$}<arg name=\"{argument}\" type=\"{signature}\"/>",
            ""
        )?;
    }
    writeln!(writer, "{:level$}</signal>", "")
}

#[async_trait]
impl Interface for Notifications {
    fn name() -> InterfaceName<'static> {
        InterfaceName::from_static_str_unchecked(NAME)
    }

    // One at a time, so an app's calls are carried out in the order it made them.
    fn spawn_tasks_for_methods(&self) -> bool {
        false
    }

    async fn get(
        &self,
        _property_name: &str,
        _server: &ObjectServer,
        _connection: &Connection,
        _header: Option<&Header<'_>>,
        _emitter: &SignalEmitter<'_>,
    ) -> Option<Result<OwnedVariant, BoxDBusError>> {
        None
    }

    async fn get_all(
        &self,
        _object_server: &ObjectServer,
        _connection: &Connection,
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
        _connection: &Connection,
        _header: Option<&Header<'_>>,
        _emitter: &SignalEmitter<'_>,
    ) -> Option<Result<(), BoxDBusError>> {
        None
    }

    fn call<'call>(
        &'call self,
        _server: &'call ObjectServer,
        connection: &'call Connection,
        msg: &'call Message,
        name: MemberName<'call>,
    ) -> DispatchResult<'call> {
        match Method::named(name.as_str()) {
            Some(Method::Notify) => DispatchResult::new_async(connection, msg, self.notify(msg)),
            Some(Method::CloseNotification) => {
                DispatchResult::new_async(connection, msg, self.close(msg))
            }
            Some(Method::GetCapabilities) => answer(connection, msg, (CAPABILITIES.to_vec(),)),
            Some(Method::GetServerInformation) => answer(connection, msg, INFORMATION),
            None => DispatchResult::NotFound,
        }
    }

    fn call_mut<'call>(
        &'call mut self,
        _server: &'call ObjectServer,
        _connection: &'call Connection,
        _msg: &'call Message,
        _name: MemberName<'call>,
    ) -> DispatchResult<'call> {
        DispatchResult::NotFound
    }

    fn introspect_to_writer(&self, writer: &mut dyn Write, level: usize) {
        // Writing into the string zbus gives cannot fail.
        let _ = write_interface(writer, level);
    }
}

/// Answers `message` with `reply`.
fn answer<'call, T>(
    connection: &'call Connection,
    message: &'call Message,
    reply: T,
) -> DispatchResult<'call>
where
    T: serde::Serialize + zbus::DynamicType + Send + Sync + 'call,
{
    let reply = std::future::ready(Ok::<T, fdo::Error>(reply));
    DispatchResult::new_async(connection, message, reply)
}

#[cfg(test)]
mod tests;
