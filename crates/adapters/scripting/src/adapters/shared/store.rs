//! What both engines share in `sys.store`: whose data a module reads and writes, and the errors.
use cranky_store::domain::{OwnerName, StoreError, Value};
use cranky_store::ports::{OwnerStore, Store};
use std::sync::{Arc, OnceLock};

/// The owners Cranky keeps for itself, which no script reaches.
const RESERVED: &str = "cranky.";

/// The most items the lists and maps of one value hold between them: past it the value is over
/// the 64 KiB an owner may save, as no item takes under two bytes there.
pub(in crate::adapters) const MAX_ITEMS: usize = 32_768;

/// What keeps the engine's value from having a form that can be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::adapters) enum Flaw {
    /// A function, userdata or another value with no saved form.
    Unsupported,
    /// Text that is not UTF-8.
    NotUtf8,
    /// A map key that is not text.
    KeyNotText,
    /// Lists and maps nested too deep, or a table that holds itself.
    TooDeep,
    /// More items than a saved value can hold.
    TooLarge,
}

/// Why a `sys.store` call is a script error.
#[derive(Debug, thiserror::Error)]
pub(in crate::adapters) enum Refusal {
    /// The module's script name cannot own data.
    #[error(
        "sys.store: the module {0:?} cannot save data: its name must be 1 to 64 of A-Z, a-z, 0-9, '.', '_' and '-', and not start with \"cranky.\""
    )]
    Owner(String),
    /// The key is not text.
    #[error("sys.store: a key must be text in UTF-8")]
    Key,
    /// The store refused the change.
    #[error("sys.store: {0}")]
    Store(#[from] StoreError),
    /// The value has no saved form.
    #[error("sys.store: key {key:?}: {reason}")]
    Value { key: String, reason: &'static str },
}

impl Refusal {
    /// The refusal of the value under `key` for `flaw`.
    pub(in crate::adapters) fn flawed(flaw: Flaw, key: &str) -> Self {
        let key = key.to_string();
        let reason = match flaw {
            Flaw::TooDeep => return StoreError::TooDeep { key }.into(),
            Flaw::TooLarge => return StoreError::TooLarge { key }.into(),
            Flaw::Unsupported => "a function or userdata cannot be saved",
            Flaw::NotUtf8 => "text that is not UTF-8 cannot be saved",
            Flaw::KeyNotText => "a saved map needs text keys",
        };
        Self::Value { key, reason }
    }
}

/// One module's way to its saved data, which it opens at its first call.
#[derive(Clone)]
pub(in crate::adapters) struct ScriptStore {
    store: Arc<dyn Store>,
    module: Arc<str>,
    handle: Arc<OnceLock<Arc<dyn OwnerStore>>>,
}

impl ScriptStore {
    /// The data of the module `module` in `store`.
    pub(in crate::adapters) fn new(store: Arc<dyn Store>, module: &str) -> Self {
        Self {
            store,
            module: module.into(),
            handle: Arc::default(),
        }
    }

    /// The handle on the module's data, opening it the first time.
    fn owner(&self) -> Result<&dyn OwnerStore, Refusal> {
        let name = OwnerName::parse(&self.module)
            .ok()
            .filter(|name| !name.as_str().starts_with(RESERVED))
            .ok_or_else(|| Refusal::Owner(self.module.to_string()))?;
        Ok(self.handle.get_or_init(|| self.store.open(&name)).as_ref())
    }

    /// A copy of the value under `key`, [`Value::Null`] when there is none.
    pub(in crate::adapters) fn get(&self, key: &str) -> Result<Value, Refusal> {
        Ok(self.owner()?.get(key).unwrap_or(Value::Null))
    }

    /// Saves `value` under `key`; [`Value::Null`] removes the key.
    pub(in crate::adapters) fn set(&self, key: &str, value: Value) -> Result<(), Refusal> {
        if value == Value::Null {
            return self.delete(key);
        }
        Ok(self.owner()?.set(key, value)?)
    }

    /// Removes `key`; a key that is not there is no error.
    pub(in crate::adapters) fn delete(&self, key: &str) -> Result<(), Refusal> {
        Ok(self.owner()?.delete(key)?)
    }
}
