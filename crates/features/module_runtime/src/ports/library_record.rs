//! The record of the libraries a module's scripts asked for, and of the style sheets those
//! libraries declared.
use cranky_render::styling::domain::StyleSheetName;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};

/// The names of the libraries a module asked for and the sheets they declared, as they stand
/// when read: clones share one record, so a holder also sees what was recorded after it got its
/// clone.
#[derive(Debug, Clone, Default)]
pub struct LibraryRecord(Arc<Mutex<Recorded>>);

/// What a [`LibraryRecord`] holds.
#[derive(Debug, Default)]
struct Recorded {
    asked: BTreeSet<String>,
    /// Each library with a sheet it declared, in the order the libraries finished loading. Only
    /// ever appended to, so its length says whether it changed.
    declared: Vec<(String, StyleSheetName)>,
}

impl LibraryRecord {
    /// Records that the library `name` was asked for.
    pub fn insert(&self, name: &str) {
        self.locked().asked.insert(name.to_owned());
    }

    /// Whether the library `name` has been asked for.
    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.locked().asked.contains(name)
    }

    /// Every name asked for so far, sorted.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.locked().asked.iter().cloned().collect()
    }

    /// Records that the library `library` declares `sheets`, once it has loaded.
    pub fn declare(&self, library: &str, sheets: &[StyleSheetName]) {
        let mut recorded = self.locked();
        for sheet in sheets {
            push_new(&mut recorded.declared, (library.to_owned(), sheet.clone()));
        }
    }

    /// Each library with a sheet it declared, an imported library before the one importing it.
    #[must_use]
    pub fn declared(&self) -> Vec<(String, StyleSheetName)> {
        self.locked().declared.clone()
    }

    /// How many declarations there are, which grows whenever a library brings a sheet.
    #[must_use]
    pub fn declared_count(&self) -> usize {
        self.locked().declared.len()
    }

    /// Whether a library declares `sheet`.
    #[must_use]
    pub fn declares(&self, sheet: &StyleSheetName) -> bool {
        self.locked()
            .declared
            .iter()
            .any(|(_, declared)| declared == sheet)
    }

    /// The sheets of a module whose own list is `own`, in cascade order: those its libraries
    /// declare, then `own`. Each comes once, and one `own` lists stays where it is there.
    #[must_use]
    pub fn sheets_with(&self, own: &[StyleSheetName]) -> Vec<StyleSheetName> {
        let brought = self.declared().into_iter().map(|(_, sheet)| sheet);
        let brought = brought.filter(|sheet| !own.contains(sheet));
        let mut sheets = Vec::new();
        for sheet in brought.chain(own.iter().cloned()) {
            push_new(&mut sheets, sheet);
        }
        sheets
    }

    /// The record, even when a holder panicked.
    fn locked(&self) -> MutexGuard<'_, Recorded> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Appends `item` unless `list` already has it.
fn push_new<Item: PartialEq>(list: &mut Vec<Item>, item: Item) {
    if !list.contains(&item) {
        list.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clone_sees_the_names_recorded_after_it_was_made() {
        let record = LibraryRecord::default();
        let held = record.clone();

        record.insert("words");
        record.insert("options");
        record.insert("words");

        assert!(held.contains("words"));
        assert!(!held.contains("unused"));
        assert_eq!(held.names(), ["options", "words"]);
    }

    fn sheets(names: &[&str]) -> Vec<StyleSheetName> {
        names
            .iter()
            .map(|name| StyleSheetName::new(*name).unwrap())
            .collect()
    }

    #[test]
    fn library_sheets_come_first_once_and_a_listed_one_stays_in_the_own_list() {
        let record = LibraryRecord::default();
        record.declare("parts", &sheets(&["card", "parts"]));
        record.declare("sliders", &sheets(&["slider", "card"]));

        assert_eq!(
            record.sheets_with(&sheets(&["volume", "parts", "volume"])),
            sheets(&["card", "slider", "volume", "parts"])
        );
    }

    #[test]
    fn declaring_the_same_sheets_again_does_not_grow_the_record() {
        let record = LibraryRecord::default();
        record.declare("parts", &sheets(&["card"]));
        record.declare("parts", &sheets(&["card"]));

        assert_eq!(record.declared_count(), 1);
        assert!(record.declares(&StyleSheetName::new("card").unwrap()));
        assert!(!record.declares(&StyleSheetName::new("slider").unwrap()));
    }
}
