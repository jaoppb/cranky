//! The data of one owner and the form it has in a file.
use super::value::Flaw;
use super::{StoreError, Value};
use std::collections::BTreeMap;

/// The longest file of one owner.
pub(crate) const MAX_FILE_BYTES: u64 = 65_536;

/// The version of the file's layout this Cranky writes and reads.
const VERSION: i64 = 1;

/// The longest key, in bytes.
const MAX_KEY_BYTES: usize = 128;

/// Whether an edit altered the data, which is what has to be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    /// The data differs from before.
    Altered,
    /// The data is as it was.
    Unchanged,
}

/// Why the bytes of a file are not a document.
#[derive(Debug, thiserror::Error)]
pub(crate) enum FileFault {
    /// The bytes are not JSON.
    #[error("not JSON: {0}")]
    NotJson(#[from] serde_json::Error),
    /// The JSON is not `{"v":…,"data":{…}}` with keys and values that can be saved.
    #[error("not the shape of saved data")]
    Shape,
    /// The layout is one this Cranky does not know.
    #[error("unknown version {0}")]
    Version(serde_json::Value),
}

/// The keys and values of one owner, which can always be written as its file.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Document {
    entries: BTreeMap<String, Value>,
}

impl Document {
    pub(crate) fn get(&self, key: &str) -> Option<Value> {
        self.entries.get(key).cloned()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Puts `value` under `key`.
    pub(crate) fn set(&mut self, key: &str, value: Value) -> Result<Change, StoreError> {
        check_key(key)?;
        check_value(key, &value)?;
        if self.entries.get(key) == Some(&value) {
            return Ok(Change::Unchanged);
        }
        let previous = self.entries.insert(key.to_string(), value);
        if self.fits() {
            return Ok(Change::Altered);
        }
        self.restore(key, previous);
        Err(StoreError::TooLarge {
            key: key.to_string(),
        })
    }

    /// Takes `key` away; a key that is not there is no error.
    pub(crate) fn delete(&mut self, key: &str) -> Result<Change, StoreError> {
        check_key(key)?;
        Ok(match self.entries.remove(key) {
            Some(_) => Change::Altered,
            None => Change::Unchanged,
        })
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    /// The bytes of the file that holds the document.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let data: serde_json::Map<_, _> = self
            .entries
            .iter()
            .map(|(key, value)| (key.clone(), value.to_json()))
            .collect();
        format!(
            "{{\"v\":{VERSION},\"data\":{}}}",
            serde_json::Value::from(data)
        )
        .into_bytes()
    }

    /// The document `bytes`, the content of a file, hold.
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, FileFault> {
        let serde_json::Value::Object(mut file) = serde_json::from_slice(bytes)? else {
            return Err(FileFault::Shape);
        };
        let version = file.remove("v").ok_or(FileFault::Shape)?;
        if version.as_i64() != Some(VERSION) {
            return Err(FileFault::Version(version));
        }
        match (file.remove("data"), file.is_empty()) {
            (Some(serde_json::Value::Object(data)), true) => Self::from_data(data),
            _ => Err(FileFault::Shape),
        }
    }

    fn from_data(data: serde_json::Map<String, serde_json::Value>) -> Result<Self, FileFault> {
        let mut document = Self::default();
        for (key, json) in data {
            let value = Value::from_json(json).ok_or(FileFault::Shape)?;
            check_key(&key).map_err(|_| FileFault::Shape)?;
            check_value(&key, &value).map_err(|_| FileFault::Shape)?;
            document.entries.insert(key, value);
        }
        Ok(document)
    }

    fn fits(&self) -> bool {
        u64::try_from(self.encode().len()).is_ok_and(|length| length <= MAX_FILE_BYTES)
    }

    fn restore(&mut self, key: &str, previous: Option<Value>) {
        match previous {
            Some(value) => self.entries.insert(key.to_string(), value),
            None => self.entries.remove(key),
        };
    }
}

fn check_key(key: &str) -> Result<(), StoreError> {
    if key.is_empty() || key.len() > MAX_KEY_BYTES {
        return Err(StoreError::Key {
            key: key.to_string(),
        });
    }
    Ok(())
}

fn check_value(key: &str, value: &Value) -> Result<(), StoreError> {
    let key = || key.to_string();
    match value.flaw() {
        Some(Flaw::TooDeep) => Err(StoreError::TooDeep { key: key() }),
        Some(Flaw::NotFinite) => Err(StoreError::NotFinite { key: key() }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests;
