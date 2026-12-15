//! `NodeKey`, the key a script gives a node so it keeps its identity across renders, and `NodeId`, the
//! random id every node gets when it is built, which names nodes in patches.
use crate::vdom::domain::errors::VdomError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A script-given key that identifies a node among its siblings across renders, so a keyed list can
/// reorder without losing interaction state; never empty or whitespace.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct NodeKey(String);

impl NodeKey {
    /// Creates a new `NodeKey`.
    ///
    /// # Errors
    ///
    /// Returns `VdomError::InvalidNodeKey` if the key is empty or whitespace.
    pub fn new(key: impl Into<String>) -> Result<Self, VdomError> {
        let node_key = key.into();
        if node_key.trim().is_empty() {
            return Err(VdomError::InvalidNodeKey(
                "NodeKey cannot be empty or whitespace".to_string(),
            ));
        }
        Ok(Self(node_key))
    }

    /// The key as written.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for NodeKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl<'de> Deserialize<'de> for NodeKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let node_key = String::deserialize(deserializer)?;
        Self::new(node_key).map_err(serde::de::Error::custom)
    }
}

/// A node's identity across renders, which the differ matches nodes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NodeId(Uuid);

impl NodeId {
    /// A fresh, unique identity.
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for NodeId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for NodeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests_node_key {
    use super::*;

    #[test]
    fn test_node_key_validation() {
        assert!(NodeKey::new("valid-key_123").is_ok());
        assert!(NodeKey::new("").is_err());
        assert!(NodeKey::new("   ").is_err());

        let key = NodeKey::new("tab-1").unwrap();
        assert_eq!(key.as_str(), "tab-1");
        assert_eq!(key.to_string(), "tab-1");
    }
}

#[cfg(test)]
mod tests_node_id {
    use super::*;

    #[test]
    fn test_node_id_creation_and_uniqueness() {
        let id1 = NodeId::new();
        let id2 = NodeId::new();
        assert_ne!(id1, id2);
        assert_eq!(id1, NodeId::from_uuid(*id1.uuid()));
        assert_eq!(id1.to_string(), id1.uuid().to_string());
    }
}

#[cfg(test)]
mod test_accessors {
    use super::*;

    impl NodeId {
        #[must_use]
        pub(crate) const fn from_uuid(uuid: Uuid) -> Self {
            Self(uuid)
        }

        #[must_use]
        pub(crate) const fn uuid(&self) -> &Uuid {
            &self.0
        }
    }
}
