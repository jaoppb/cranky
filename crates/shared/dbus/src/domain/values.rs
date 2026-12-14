//! `DBus` values as scripts see them, and the property state published on the signal hub.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::types::PropertyName;

/// A `DBus` variant converted into the few shapes scripts can consume; serialises untagged, as the
/// bare value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DBusValue {
    /// An `s` (string) or `o` (object path) value, as its text; signatures are not converted and
    /// become `Null`.
    String(String),
    /// An `n`, `q`, `i`, `u`, `x` or `t` integer widened to `i64` (a `u64` above `i64::MAX`
    /// saturates); bytes become `Null`.
    Int(i64),
    /// A `d` (IEEE 754 double) value, unchanged.
    Float(f64),
    /// A `b` value, unchanged.
    Bool(bool),
    /// An array, element by element.
    Array(Vec<Self>),
    /// A dictionary with string keys; entries with a non-string key are dropped.
    Dict(HashMap<String, Self>),
    /// A value the conversion does not support: bytes, signatures, structs and fds.
    Null,
}

/// The properties of one interface, from `GetAll` or one `PropertiesChanged` signal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PropertiesMap(HashMap<PropertyName, DBusValue>);

impl PropertiesMap {
    /// Wraps the properties of one interface as given.
    #[must_use]
    pub const fn new(inner: HashMap<PropertyName, DBusValue>) -> Self {
        Self(inner)
    }

    /// The value of one property, or `None` when the interface did not report it.
    #[must_use]
    pub fn get(&self, name: &PropertyName) -> Option<&DBusValue> {
        self.0.get(name)
    }

    #[must_use]
    pub(crate) fn iter(&self) -> std::collections::hash_map::Iter<'_, PropertyName, DBusValue> {
        self.0.iter()
    }
}

impl<'a> IntoIterator for &'a PropertiesMap {
    type Item = (&'a PropertyName, &'a DBusValue);
    type IntoIter = std::collections::hash_map::Iter<'a, PropertyName, DBusValue>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// The properties of every watched D-Bus object, as the hub publishes them to modules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DBusState {
    properties: HashMap<String, DBusValue>,
}

impl DBusState {
    /// Wraps the properties as collected; nothing is validated.
    #[must_use]
    pub const fn new(properties: HashMap<String, DBusValue>) -> Self {
        Self { properties }
    }

    /// The properties keyed by the object path and name they were reported under.
    #[must_use]
    pub const fn properties(&self) -> &HashMap<String, DBusValue> {
        &self.properties
    }
}
