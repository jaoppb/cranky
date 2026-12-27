//! The keys of a table however it is written: a `[table]`, a dotted one or an inline `{ .. }`,
//! taken out and put back in order, so a rewrite keeps comments and the order of the file.

use toml_edit::{InlineTable, Item, Key, Table, Value};

/// A table whose keys can be taken out and put back.
pub(super) trait Entries {
    /// Every key with its value, in file order, leaving the table empty.
    fn take(&mut self) -> Vec<(Key, Item)>;

    /// Appends `item` under `key`, as both are written.
    fn put(&mut self, key: &Key, item: Item);
}

impl Entries for Table {
    fn take(&mut self) -> Vec<(Key, Item)> {
        let names: Vec<String> = self.iter().map(|(name, _)| name.to_owned()).collect();
        names
            .iter()
            .filter_map(|name| self.remove_entry(name))
            .collect()
    }

    fn put(&mut self, key: &Key, item: Item) {
        self.insert_formatted(key, item);
    }
}

impl Entries for InlineTable {
    fn take(&mut self) -> Vec<(Key, Item)> {
        let names: Vec<String> = self.iter().map(|(name, _)| name.to_owned()).collect();
        names
            .iter()
            .filter_map(|name| self.remove_entry(name))
            .map(|(key, value)| (key, Item::Value(value)))
            .collect()
    }

    /// An inline table holds values only, so a `[table]` put in one becomes inline.
    fn put(&mut self, key: &Key, item: Item) {
        if let Ok(value) = item.into_value() {
            self.insert_formatted(key, value);
        }
    }
}

/// The keys of `item` when it is a table of either kind.
pub(super) fn table_of(item: &mut Item) -> Option<&mut dyn Entries> {
    match item {
        Item::Table(table) => Some(table),
        Item::Value(Value::InlineTable(table)) => Some(table),
        _ => None,
    }
}

/// Runs `edit` on every value of `table`, which keeps its keys and their order.
pub(super) fn edit_each(table: &mut dyn Entries, mut edit: impl FnMut(&Key, &mut Item)) {
    for (key, mut item) in table.take() {
        edit(&key, &mut item);
        table.put(&key, item);
    }
}

/// Runs `edit` on the value of `name` in `table`, when it has one.
pub(super) fn edit_key(table: &mut dyn Entries, name: &str, mut edit: impl FnMut(&mut Item)) {
    edit_each(table, |key, item| {
        if key.get() == name {
            edit(item);
        }
    });
}

/// Runs `edit` on each rule of `rules`, written as `[[rule]]` tables or as an array, with its
/// position from 0.
pub(super) fn edit_rules(rules: &mut Item, mut edit: impl FnMut(usize, &mut dyn Entries)) {
    if let Some(tables) = rules.as_array_of_tables_mut() {
        for (index, rule) in tables.iter_mut().enumerate() {
            edit(index, rule);
        }
    }
    if let Some(array) = rules.as_array_mut() {
        let inline = array.iter_mut().filter_map(Value::as_inline_table_mut);
        for (index, rule) in inline.enumerate() {
            edit(index, rule);
        }
    }
}
