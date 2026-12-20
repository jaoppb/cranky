//! The table of entries, one per `<bar>/<module>` name.
use super::entry::ModuleStats;
use cranky_primitives::{BarName, ModuleKey, ModuleName};
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

/// The name an entry is kept under: a module's key without its instance id, so every copy of a
/// name, wherever it is embedded, writes into the same entry. Displays as `<bar>/<module>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StatsKey {
    bar: BarName,
    module: ModuleName,
}

impl StatsKey {
    /// The bar the module belongs to.
    #[must_use]
    pub const fn bar(&self) -> &BarName {
        &self.bar
    }

    /// The name of the module's script.
    #[must_use]
    pub const fn module(&self) -> &ModuleName {
        &self.module
    }
}

impl From<&ModuleKey> for StatsKey {
    fn from(key: &ModuleKey) -> Self {
        Self {
            bar: key.bar().clone(),
            module: key.name().clone(),
        }
    }
}

impl fmt::Display for StatsKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.bar, self.module)
    }
}

/// Every entry of one run. Entries are never removed, so the totals of a name continue across a
/// reload of the module or of the configuration.
#[derive(Debug, Default)]
pub struct StatsTable {
    entries: Mutex<HashMap<StatsKey, Arc<ModuleStats>>>,
}

impl StatsTable {
    /// The entry of `key`, made on first use. The lock is held only for this lookup.
    #[must_use]
    pub fn entry(&self, key: &StatsKey) -> Arc<ModuleStats> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = entries.get(key) {
            return Arc::clone(entry);
        }
        let entry = Arc::new(ModuleStats::new());
        entries.insert(key.clone(), Arc::clone(&entry));
        entry
    }

    /// Every entry with its key, in no particular order: the reader sorts.
    #[must_use]
    pub fn entries(&self) -> Vec<(StatsKey, Arc<ModuleStats>)> {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries
            .iter()
            .map(|(key, entry)| (key.clone(), Arc::clone(entry)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_primitives::ModuleInstanceId;

    fn key(bar: &str, name: &str, instance: Option<&str>) -> ModuleKey {
        ModuleKey::new(
            BarName::new(bar).unwrap(),
            ModuleName::new(name),
            instance.map(ModuleInstanceId::new),
        )
    }

    #[test]
    fn test_copies_of_a_name_share_one_entry_whatever_their_instance() {
        let table = StatsTable::default();
        let first = table.entry(&StatsKey::from(&key("main", "clock", None)));
        let second = table.entry(&StatsKey::from(&key("main", "clock", Some("two"))));
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(table.entries().len(), 1);
    }

    #[test]
    fn test_two_content_variants_of_a_bar_share_one_entry() {
        use cranky_primitives::ContentVariant;
        let table = StatsTable::default();
        let plain = key("main", "clock", None);
        let ruled = plain.clone().in_variant(ContentVariant::new(vec![1]));
        assert_ne!(plain, ruled);
        let first = table.entry(&StatsKey::from(&plain));
        let second = table.entry(&StatsKey::from(&ruled));
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(StatsKey::from(&ruled).to_string(), "main/clock");
    }

    #[test]
    fn test_the_same_name_in_another_bar_is_another_entry() {
        let table = StatsTable::default();
        let main = table.entry(&StatsKey::from(&key("main", "clock", None)));
        let other = table.entry(&StatsKey::from(&key("dock", "clock", None)));
        assert!(!Arc::ptr_eq(&main, &other));
        assert_eq!(table.entries().len(), 2);
    }

    #[test]
    fn test_a_key_displays_as_bar_and_module() {
        let stats_key = StatsKey::from(&key("main", "clock", Some("two")));
        assert_eq!(stats_key.to_string(), "main/clock");
    }
}
