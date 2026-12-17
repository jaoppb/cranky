//! The port every `DBus` consumer talks to, and its error type.

use crate::domain::{
    BusObject, BusType, DBusSubscription, DBusValue, Destination, Interface, MethodCall,
    NameChangedStream, PropertiesMap, PropertyChangedStream, QualifiedMember, SignalStream,
};
use async_trait::async_trait;
use thiserror::Error;

/// Failures of `DbusConnectionPort` operations.
#[derive(Error, Debug)]
pub enum DbusConnectionError {
    /// The bus could not be connected at startup, so it has no connection to use.
    #[error("Connection not initialized for bus: {0:?}")]
    NotInitialized(BusType),
    /// The remote method call, or decoding its reply, failed.
    #[error("Method call failed: {0}")]
    MethodCallFailed(String),
    /// Building the match rule or opening the signal stream failed.
    #[error("Subscription failed: {0}")]
    SubscriptionFailed(String),
    /// Reserved for property reads; not produced today, `GetAll` failures surface as
    /// `MethodCallFailed`.
    #[error("Property read failed: {0}")]
    PropertyReadFailed(String),
}

/// High-level `DBus` bus operations port.
/// Consumers use this to interact with `DBus` without knowing the underlying implementation.
/// Implemented by a connected adapter.
#[async_trait]
pub trait DbusConnectionPort: Send + Sync {
    /// Call a method on a `DBus` interface and return the result as a `DBusValue`.
    ///
    /// # Errors
    ///
    /// Returns `DbusConnectionError` if the method call or serialization fails.
    async fn call_method(
        &self,
        object: &BusObject,
        method: &QualifiedMember,
    ) -> Result<DBusValue, DbusConnectionError>;

    /// Call a method with arguments on a `DBus` interface and return the result as a `DBusValue`.
    ///
    /// # Errors
    ///
    /// Returns `DbusConnectionError` if an argument is invalid, or if the method call or
    /// serialization fails.
    async fn call(
        &self,
        object: &BusObject,
        call: &MethodCall,
    ) -> Result<DBusValue, DbusConnectionError>;

    /// Get all properties from a `DBus` interface.
    ///
    /// # Errors
    ///
    /// Returns `DbusConnectionError` if getting properties fails.
    async fn get_all_properties(
        &self,
        object: &BusObject,
        interface: &Interface,
    ) -> Result<PropertiesMap, DbusConnectionError>;

    /// Subscribe to the `PropertiesChanged` signals `object` sends.
    /// Returns a stream of `(interface_name, changed_properties)` tuples.
    ///
    /// # Errors
    ///
    /// Returns `DbusConnectionError` if creating the match rule or subscription fails.
    async fn subscribe_properties_changed(
        &self,
        object: &BusObject,
    ) -> Result<PropertyChangedStream, DbusConnectionError>;

    /// List all currently owned bus names.
    ///
    /// # Errors
    ///
    /// Returns `DbusConnectionError` if calling `ListNames` fails.
    async fn list_names(&self, bus: BusType) -> Result<Vec<Destination>, DbusConnectionError>;

    /// Subscribe to `NameOwnerChanged` signals for tracking bus name appearance/disappearance.
    ///
    /// # Errors
    ///
    /// Returns `DbusConnectionError` if subscribing to name changes fails.
    async fn subscribe_name_changes(
        &self,
        bus: BusType,
    ) -> Result<NameChangedStream, DbusConnectionError>;

    /// Subscribe to an arbitrary `DBus` signal.
    ///
    /// # Errors
    ///
    /// Returns `DbusConnectionError` if building the match rule or subscribing fails.
    async fn subscribe_signal(
        &self,
        sub: DBusSubscription,
    ) -> Result<SignalStream, DbusConnectionError>;
}

/// A bus with no connection: every request fails with `NotInitialized`.
#[derive(Debug)]
pub struct DisconnectedBus;

#[async_trait]
impl DbusConnectionPort for DisconnectedBus {
    async fn call_method(
        &self,
        object: &BusObject,
        _method: &QualifiedMember,
    ) -> Result<DBusValue, DbusConnectionError> {
        Err(DbusConnectionError::NotInitialized(object.bus()))
    }

    async fn call(
        &self,
        object: &BusObject,
        _call: &MethodCall,
    ) -> Result<DBusValue, DbusConnectionError> {
        Err(DbusConnectionError::NotInitialized(object.bus()))
    }

    async fn get_all_properties(
        &self,
        object: &BusObject,
        _interface: &Interface,
    ) -> Result<PropertiesMap, DbusConnectionError> {
        Err(DbusConnectionError::NotInitialized(object.bus()))
    }

    async fn subscribe_properties_changed(
        &self,
        object: &BusObject,
    ) -> Result<PropertyChangedStream, DbusConnectionError> {
        Err(DbusConnectionError::NotInitialized(object.bus()))
    }

    async fn list_names(&self, bus: BusType) -> Result<Vec<Destination>, DbusConnectionError> {
        Err(DbusConnectionError::NotInitialized(bus))
    }

    async fn subscribe_name_changes(
        &self,
        bus: BusType,
    ) -> Result<NameChangedStream, DbusConnectionError> {
        Err(DbusConnectionError::NotInitialized(bus))
    }

    async fn subscribe_signal(
        &self,
        sub: DBusSubscription,
    ) -> Result<SignalStream, DbusConnectionError> {
        Err(DbusConnectionError::SubscriptionFailed(format!("{sub:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{DBusArg, Member, Path};

    #[test]
    fn a_call_on_a_disconnected_bus_is_not_initialized() {
        let object = BusObject::new(
            BusType::Session,
            Destination::new("org.example"),
            Path::new("/org/example"),
        );
        let call = MethodCall::new(
            QualifiedMember::new(Interface::new("org.example.Interface"), Member::new("Do")),
            vec![DBusArg::Int64(1)],
        );
        let result = cranky_test_utils::block_on(DisconnectedBus.call(&object, &call));
        assert!(matches!(
            result,
            Err(DbusConnectionError::NotInitialized(BusType::Session))
        ));
    }
}
