//! Newtypes for the strings that identify a tray item on the bus and describe it.
use serde::{Deserialize, Serialize};

/// Key of a tray item in the registry and in the hub's state: its bus name followed by its object
/// path, so it is unique across items.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct SystrayId(String);

impl SystrayId {
    /// Wraps an id as given, without checking its shape.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
    /// The id as given.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for SystrayId {
    fn from(id: &str) -> Self {
        Self::new(id)
    }
}

impl From<String> for SystrayId {
    fn from(id: String) -> Self {
        Self::new(id)
    }
}

/// D-Bus bus name that owns a tray item, used to address calls to it and to drop the item when
/// that name loses its owner.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct Destination(String);

impl Destination {
    /// Wraps a bus name as given.
    pub fn new(dest: impl Into<String>) -> Self {
        Self(dest.into())
    }
    /// The bus name as given.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The D-Bus object path of a tray item or its menu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct ObjectPath(String);

impl ObjectPath {
    /// Wraps an object path as given.
    pub fn new(path: impl Into<String>) -> Self {
        Self(path.into())
    }
    /// The object path as given.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where a tray item lives on the bus: the bus name that owns it and its object path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystrayAddress {
    destination: Destination,
    path: ObjectPath,
}

impl SystrayAddress {
    /// The address of the item at `destination` and `path`.
    #[must_use]
    pub const fn new(destination: Destination, path: ObjectPath) -> Self {
        Self { destination, path }
    }

    /// The bus name that owns the item.
    #[must_use]
    pub const fn destination(&self) -> &Destination {
        &self.destination
    }

    /// The item's object path.
    #[must_use]
    pub const fn path(&self) -> &ObjectPath {
        &self.path
    }

    /// The item's key in the registry and the hub's state: its bus name followed by its object
    /// path.
    #[must_use]
    pub fn id(&self) -> SystrayId {
        SystrayId::new(format!(
            "{}{}",
            self.destination.as_str(),
            self.path.as_str()
        ))
    }

    #[must_use]
    pub(crate) fn into_parts(self) -> (Destination, ObjectPath) {
        (self.destination, self.path)
    }
}

/// The title of a tray item.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct Title(String);

impl Title {
    /// Wraps a title as reported.
    pub fn new(title: impl Into<String>) -> Self {
        Self(title.into())
    }
}

/// The id an item gives itself, apart from its address.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct ItemId(String);

impl ItemId {
    /// Wraps an item id as reported.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// The id of the window an item belongs to.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct WindowId(u32);

impl WindowId {
    /// Wraps a window id as reported.
    #[must_use]
    pub const fn new(id: u32) -> Self {
        Self(id)
    }
}

/// Whether a tray item only offers its context menu, so a primary click opens it.
///
/// This is the SNI `ItemIsMenu` property, serialized as the `bool` the property and the scripts
/// carry (`true` for a menu-only item).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(from = "bool", into = "bool")]
pub enum ItemIsMenu {
    /// The item only offers its context menu.
    MenuOnly,
    /// The item can be activated.
    Activatable,
}

impl From<bool> for ItemIsMenu {
    /// `true` is [`ItemIsMenu::MenuOnly`], as on the bus.
    fn from(item_is_menu: bool) -> Self {
        if item_is_menu {
            Self::MenuOnly
        } else {
            Self::Activatable
        }
    }
}

impl From<ItemIsMenu> for bool {
    fn from(item_is_menu: ItemIsMenu) -> Self {
        matches!(item_is_menu, ItemIsMenu::MenuOnly)
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl ItemId {
        #[must_use]
        pub(crate) fn as_str(&self) -> &str {
            &self.0
        }
    }

    impl WindowId {
        #[must_use]
        pub(crate) const fn value(self) -> u32 {
            self.0
        }
    }
}
