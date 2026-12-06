//! Subscription requests and the stream types the connection port returns.

use std::pin::Pin;

use futures::Stream;
use serde::{Deserialize, Serialize};

use super::types::{BusType, Destination, Interface, Member, Path};
use super::values::{DBusValue, PropertiesMap};

/// A script's request to watch `DBus` signals, parsed from its `metadata()`; each `None` field
/// matches any value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DBusSubscription {
    bus: BusType,
    destination: Option<Destination>,
    path: Option<Path>,
    interface: Option<Interface>,
    member: Option<Member>,
}

impl DBusSubscription {
    /// Builds a subscription to every signal on `bus`; the `with_*` filters narrow it. A
    /// `PropertiesChanged` member with a destination and path is watched as property updates,
    /// anything else as a raw signal match rule.
    #[must_use]
    pub const fn new(bus: BusType) -> Self {
        Self {
            bus,
            destination: None,
            path: None,
            interface: None,
            member: None,
        }
    }

    /// Only signals sent by `destination`, when given.
    #[must_use]
    pub fn with_destination(mut self, destination: Option<Destination>) -> Self {
        self.destination = destination;
        self
    }

    /// Only signals from the object at `path`, when given.
    #[must_use]
    pub fn with_path(mut self, path: Option<Path>) -> Self {
        self.path = path;
        self
    }

    /// Only signals of `interface`, when given.
    #[must_use]
    pub fn with_interface(mut self, interface: Option<Interface>) -> Self {
        self.interface = interface;
        self
    }

    /// Only the signal named `member`, when given.
    #[must_use]
    pub fn with_member(mut self, member: Option<Member>) -> Self {
        self.member = member;
        self
    }

    /// The bus the subscription listens on.
    #[must_use]
    pub const fn bus(&self) -> BusType {
        self.bus
    }
    /// The bus name signals must come from, or `None` for any sender.
    #[must_use]
    pub const fn destination(&self) -> Option<&Destination> {
        self.destination.as_ref()
    }
    /// The object path signals must come from, or `None` for any path.
    #[must_use]
    pub const fn path(&self) -> Option<&Path> {
        self.path.as_ref()
    }
    /// The interface signals must belong to, or `None` for any interface.
    #[must_use]
    pub const fn interface(&self) -> Option<&Interface> {
        self.interface.as_ref()
    }
    /// The signal member, or `None` for any member.
    #[must_use]
    pub const fn member(&self) -> Option<&Member> {
        self.member.as_ref()
    }
}

/// A stream of property change signals from `DBus`.
/// Consumers await this for updates without knowing the underlying implementation.
pub type PropertyChangedStream =
    Pin<Box<dyn Stream<Item = (Interface, PropertiesMap)> + Send + Sync>>;

/// A stream of bus name ownership changes.
pub type NameChangedStream = Pin<Box<dyn Stream<Item = NameOwnerChanged> + Send + Sync>>;

/// One `NameOwnerChanged` signal: a bus name gained, lost or switched owner.
#[derive(Debug, Clone)]
pub struct NameOwnerChanged {
    name: Destination,
    old_owner: Option<Destination>,
    new_owner: Option<Destination>,
}

impl NameOwnerChanged {
    /// Describes a `NameOwnerChanged` signal: the name that changed hands, its previous owner and its new one.
    #[must_use]
    pub const fn new(
        name: Destination,
        old_owner: Option<Destination>,
        new_owner: Option<Destination>,
    ) -> Self {
        Self {
            name,
            old_owner,
            new_owner,
        }
    }
    /// The bus name whose ownership changed.
    #[must_use]
    pub const fn name(&self) -> &Destination {
        &self.name
    }
    /// True when the name just appeared on the bus (no previous owner, a new one).
    #[must_use]
    pub const fn is_new(&self) -> bool {
        self.old_owner.is_none() && self.new_owner.is_some()
    }
    /// True when the name just left the bus (a previous owner, no new one).
    #[must_use]
    pub const fn is_gone(&self) -> bool {
        self.old_owner.is_some() && self.new_owner.is_none()
    }
}

/// The signals a subscription delivers, each with the path and member it was sent for and its payload.
pub type SignalStream = Pin<Box<dyn Stream<Item = (Path, Member, DBusValue)> + Send + Sync>>;
