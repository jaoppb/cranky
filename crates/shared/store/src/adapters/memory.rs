//! The store that never touches the disk.
use super::{lock, tell_cleared};
use crate::domain::{Document, ListError, OwnerName, StoreError, Value};
use crate::ports::{OwnerStore, Store};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

/// A store for runs that must not write the user's data: a configuration check, a test, a bench.
/// It has the rules of the file store and forgets everything when dropped.
#[derive(Debug, Default)]
pub struct MemoryStore {
    owners: Mutex<BTreeMap<OwnerName, Arc<MemoryOwner>>>,
}

impl Store for MemoryStore {
    fn open(&self, owner: &OwnerName) -> Arc<dyn OwnerStore> {
        let mut owners = lock(&self.owners);
        let handle = Arc::clone(owners.entry(owner.clone()).or_default());
        drop(owners);
        handle
    }

    fn owners(&self) -> Result<BTreeSet<OwnerName>, ListError> {
        let owners = lock(&self.owners);
        let holding = owners
            .iter()
            .filter(|(_name, owner)| !lock(&owner.document).is_empty())
            .map(|(name, _owner)| name.clone())
            .collect();
        drop(owners);
        Ok(holding)
    }
}

#[derive(Debug, Default)]
struct MemoryOwner {
    document: Mutex<Document>,
    clears: watch::Sender<u64>,
}

impl OwnerStore for MemoryOwner {
    fn get(&self, key: &str) -> Option<Value> {
        lock(&self.document).get(key)
    }

    fn set(&self, key: &str, value: Value) -> Result<(), StoreError> {
        lock(&self.document).set(key, value).map(drop)
    }

    fn delete(&self, key: &str) -> Result<(), StoreError> {
        lock(&self.document).delete(key).map(drop)
    }

    fn clear(&self) -> Result<(), StoreError> {
        lock(&self.document).clear();
        tell_cleared(&self.clears);
        Ok(())
    }

    fn cleared(&self) -> watch::Receiver<u64> {
        self.clears.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(store: &MemoryStore, name: &str) -> Arc<dyn OwnerStore> {
        store.open(&OwnerName::parse(name).unwrap())
    }

    #[test]
    fn test_two_handles_on_an_owner_share_it_and_another_owner_does_not() {
        let store = MemoryStore::default();
        open(&store, "clock").set("k", Value::Integer(1)).unwrap();

        assert_eq!(open(&store, "clock").get("k"), Some(Value::Integer(1)));
        assert_eq!(open(&store, "battery").get("k"), None);
    }

    #[test]
    fn test_delete_and_clear_remove_and_only_clear_wakes() {
        let store = MemoryStore::default();
        let owner = open(&store, "clock");
        let waiter = owner.cleared();
        owner.set("a", Value::Null).unwrap();
        owner.set("b", Value::Null).unwrap();
        owner.delete("a").unwrap();
        assert_eq!(owner.get("a"), None);
        assert!(!waiter.has_changed().unwrap());

        owner.clear().unwrap();

        assert_eq!(owner.get("b"), None);
        assert!(waiter.has_changed().unwrap());
    }
}
