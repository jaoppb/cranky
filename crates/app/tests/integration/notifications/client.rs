//! An app that sends notifications, over a connection of its own.

use crate::support::{Context, Failure, Outcome, ensure_eq, within};
use futures::StreamExt;
use std::collections::HashMap;
use std::num::NonZeroUsize;
use zbus::fdo::DBusProxy;
use zbus::names::{BusName, WellKnownName};
use zbus::{Connection, MatchRule, MessageStream, Variant};

/// The name, and the interface, of a notification daemon.
pub(crate) const NAME: &str = "org.freedesktop.Notifications";

const PATH: &str = "/org/freedesktop/Notifications";

/// What one call of `Notify` sends; the rest is left empty.
#[derive(Default)]
pub(crate) struct Note<'a> {
    summary: &'a str,
    body: &'a str,
    replaces_id: u32,
    expire_timeout: i32,
    hints: HashMap<&'a str, Variant<'a>>,
    actions: Vec<&'a str>,
}

impl<'a> Note<'a> {
    pub(crate) fn new(summary: &'a str) -> Self {
        Self {
            summary,
            body: "body",
            expire_timeout: -1,
            ..Self::default()
        }
    }

    pub(crate) const fn saying(mut self, body: &'a str) -> Self {
        self.body = body;
        self
    }

    pub(crate) const fn replacing(mut self, id: u32) -> Self {
        self.replaces_id = id;
        self
    }

    pub(crate) const fn lasting(mut self, milliseconds: i32) -> Self {
        self.expire_timeout = milliseconds;
        self
    }

    /// Offers the actions of `keys`, each labelled with its key.
    pub(crate) fn offering(mut self, keys: &[&'a str]) -> Self {
        self.actions = keys.iter().flat_map(|&key| [key, key]).collect();
        self
    }

    pub(crate) fn hinted(mut self, name: &'a str, value: impl Into<Variant<'a>>) -> Self {
        self.hints.insert(name, value.into());
        self
    }
}

/// An app on the session bus, hearing the actions and closes the daemon tells.
pub(crate) struct Client {
    connection: Connection,
    closes: MessageStream,
    actions: MessageStream,
    tokens: MessageStream,
}

impl Client {
    pub(crate) async fn connect() -> Outcome<Self> {
        let connection = Connection::session().await.context("connect to the bus")?;
        let closes = Self::signals_of(&connection, "NotificationClosed").await?;
        let actions = Self::signals_of(&connection, "ActionInvoked").await?;
        let tokens = Self::signals_of(&connection, "ActivationToken").await?;
        Ok(Self {
            connection,
            closes,
            actions,
            tokens,
        })
    }

    async fn signals_of(connection: &Connection, member: &'static str) -> Outcome<MessageStream> {
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(NAME)
            .member(member)
            .build()
            .context("build the match rule")?;
        // Room for every close of a flood that nothing reads.
        MessageStream::for_match_rule(rule, connection, NonZeroUsize::new(2048))
            .await
            .context(member)
    }

    pub(crate) const fn connection(&self) -> &Connection {
        &self.connection
    }

    pub(crate) async fn call<B>(&self, member: &str, body: &B) -> zbus::Result<zbus::Message>
    where
        B: serde::Serialize + zbus::DynamicType + Sync,
    {
        self.connection
            .call_method(Some(NAME), PATH, Some(NAME), member, body)
            .await
    }

    /// Sends `note` as the app `probe`, and returns the number it was given.
    pub(crate) async fn notify(&self, note: Note<'_>) -> Outcome<u32> {
        let body = (
            "probe",
            note.replaces_id,
            "",
            note.summary,
            note.body,
            note.actions,
            note.hints,
            note.expire_timeout,
        );
        let reply = within("Notify to be answered", self.call("Notify", &body)).await?;
        let reply = reply.context("Notify")?;
        reply.body().deserialize().context("read the id")
    }

    pub(crate) async fn close(&self, id: u32) -> zbus::Result<zbus::Message> {
        self.call("CloseNotification", &id).await
    }

    /// The number and reason of the next `NotificationClosed`.
    pub(crate) async fn closed(&mut self) -> Outcome<(u32, u32)> {
        let message = within("NotificationClosed", self.closes.next()).await?;
        let message = message.context("the bus is gone")?.context("a signal")?;
        message.body().deserialize().context("read the close")
    }

    /// The number and key of the next `ActionInvoked`.
    pub(crate) async fn invoked(&mut self) -> Outcome<(u32, String)> {
        let message = within("ActionInvoked", self.actions.next()).await?;
        let message = message.context("the bus is gone")?.context("a signal")?;
        message.body().deserialize().context("read the action")
    }

    /// The number and key of the next `ActionInvoked`, with the token an `ActivationToken` told
    /// of that number before it.
    pub(crate) async fn invoked_with_token(&mut self) -> Outcome<(u32, String, String)> {
        let token = within("ActivationToken", self.tokens.next()).await?;
        let token = token.context("the bus is gone")?.context("a signal")?;
        let action = within("ActionInvoked", self.actions.next()).await?;
        let action = action.context("the bus is gone")?.context("a signal")?;
        if token.recv_position() >= action.recv_position() {
            return Err(Failure::new("ActivationToken came after its action"));
        }
        let (told, token): (u32, String) = token.body().deserialize().context("read the token")?;
        let (id, key): (u32, String) = action.body().deserialize().context("read the action")?;
        ensure_eq("the number of the token", &told, &id)?;
        Ok((id, key, token))
    }

    async fn bus(&self) -> Outcome<DBusProxy<'static>> {
        DBusProxy::new(&self.connection)
            .await
            .context("reach the bus")
    }

    /// The unique name that owns the notification name, `None` while nobody does.
    pub(crate) async fn owner(&self) -> Outcome<Option<String>> {
        let name = BusName::try_from(NAME).context("the name")?;
        match self.bus().await?.get_name_owner(name).await {
            Ok(owner) => Ok(Some(owner.to_string())),
            Err(zbus::fdo::Error::NameHasNoOwner(_)) => Ok(None),
            Err(error) => Err(Failure::new(format!("GetNameOwner: {error}"))),
        }
    }

    /// How many connections own the name or wait for it.
    pub(crate) async fn queued(&self) -> Outcome<usize> {
        let name = WellKnownName::try_from(NAME).context("the name")?;
        let owners = self.bus().await?.list_queued_owners(name).await;
        Ok(owners.map_or(0, |owners| owners.len()))
    }

    /// Waits until somebody owns the name.
    pub(crate) async fn until_owned(&self) -> Outcome {
        within("the name to be owned", self.owner_appears()).await?
    }

    /// Waits until nobody owns the name.
    pub(crate) async fn until_free(&self) -> Outcome {
        within("the name to be released", self.owner_leaves()).await?
    }

    async fn owner_appears(&self) -> Outcome {
        while self.owner().await?.is_none() {
            tokio::task::yield_now().await;
        }
        Ok(())
    }

    async fn owner_leaves(&self) -> Outcome {
        while self.owner().await?.is_some() {
            tokio::task::yield_now().await;
        }
        Ok(())
    }
}
