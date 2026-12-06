use super::dynamic::DynamicValue;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Encapsulated options map passed to module instances
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModuleOptions(HashMap<String, DynamicValue>);

impl ModuleOptions {
    /// Wraps the options a module was given.
    #[must_use]
    pub const fn new(map: HashMap<String, DynamicValue>) -> Self {
        Self(map)
    }

    /// Whether no option was given.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The option named `key`, or `None` when none was given.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&DynamicValue> {
        self.0.get(key)
    }
}
