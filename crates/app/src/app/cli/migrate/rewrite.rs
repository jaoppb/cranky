//! The text rewrite of a config: `[root]` into `[bar.main]` and the popup's `embed` into `paint`,
//! on a `toml_edit` document so comments, blank lines and the order of every key survive.

use super::error::MigrateError;
use super::popup::rename_embed;
use toml_edit::{ArrayOfTables, DocumentMut, Item, Key, Table, value};

/// The migrated text and what the migration dropped.
#[derive(Debug)]
pub(super) struct Migration {
    text: String,
    notes: Vec<String>,
}

impl Migration {
    /// The migrated config.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// What was dropped, one line each, for stderr.
    pub(super) fn notes(&self) -> &[String] {
        &self.notes
    }
}

/// `text` with `[root]` rewritten as `[bar.main]` and the popup's `embed` as `paint`, or `None`
/// when it has neither.
///
/// # Errors
///
/// Returns [`MigrateError::NotToml`] for text that is not TOML, [`MigrateError::RootWithBars`] for
/// a file with `[root]` and `[bar.*]` or `[surface.*]`, [`MigrateError::NotATable`] for a `[root]` that is not a
/// table, and [`MigrateError::PaintAndEmbed`] for a popup table with both `paint` and `embed`.
pub(super) fn rewrite(text: &str) -> Result<Option<Migration>, MigrateError> {
    let mut document = text
        .parse::<DocumentMut>()
        .map_err(|error| MigrateError::NotToml(error.to_string()))?;
    let mut notes = Vec::new();
    let rooted = migrate_root(&mut document, &mut notes)?;
    let painted = rename_embed(&mut document)?;
    if !rooted && !painted {
        return Ok(None);
    }
    Ok(Some(Migration {
        text: document.to_string(),
        notes,
    }))
}

/// Rewrites `[root]` of `document` as `[bar.main]`; `false` when it has no `[root]`.
fn migrate_root(document: &mut DocumentMut, notes: &mut Vec<String>) -> Result<bool, MigrateError> {
    let Some(root) = document.remove("root") else {
        return Ok(false);
    };
    if document.contains_key("bar") || document.contains_key("surface") {
        return Err(MigrateError::RootWithBars);
    }
    let main = bar_main(root, notes)?;
    let mut bar = Table::new();
    bar.set_implicit(true);
    bar.insert("main", Item::Table(main));
    document.insert("bar", Item::Table(bar));
    Ok(true)
}

/// The `[bar.main]` table `root` becomes, which keeps the comments and the place of `[root]`.
fn bar_main(root: Item, notes: &mut Vec<String>) -> Result<Table, MigrateError> {
    let mut main = root
        .into_table()
        .map_err(|_| MigrateError::NotATable("root"))?;
    main.set_dotted(false);
    let entries = take_entries(&mut main);
    let (mut options, mut rules) = (Table::new(), ArrayOfTables::new());
    main.insert("edge", value("top"));
    for (key, item) in entries {
        match key.get() {
            "name" => keep_module(&mut main, &key, item),
            "height" => keep(&mut main, &renamed(&key, "size"), item),
            "vertical_alignment" => notes.push(dropped("vertical_alignment", "[root]")),
            "unfocused" => rules.push(unfocused_rule(item, notes)?),
            "margin" => keep(&mut main, &key, item),
            _ => keep(&mut options, &key, item),
        }
    }
    options.set_position(main.position());
    attach(&mut main, options, rules);
    Ok(main)
}

/// Adds the `options` table and the `rules` to `main`, each only when it has something.
fn attach(main: &mut Table, options: Table, rules: ArrayOfTables) {
    if !options.is_empty() {
        main.insert("options", Item::Table(options));
    }
    if !rules.is_empty() {
        main.insert("rule", Item::ArrayOfTables(rules));
    }
}

/// The note that `key` of `table` is no longer written.
fn dropped(key: &str, table: &str) -> String {
    format!("note: `{key}` of {table} has no effect and was removed")
}

/// Every key of `table` with its value, in file order, leaving `table` empty.
fn take_entries(table: &mut Table) -> Vec<(Key, Item)> {
    let names: Vec<String> = table.iter().map(|(name, _)| name.to_owned()).collect();
    names
        .iter()
        .filter_map(|name| table.remove_entry(name))
        .collect()
}

/// Puts `item` in `table` as it was written, under `key`.
fn keep(table: &mut Table, key: &Key, item: Item) {
    table.insert_formatted(key, item);
}

/// Puts the script `item` in `table` as `module`, unless it is the default `"bar"`, which
/// `[bar.main]` does not need to name.
fn keep_module(table: &mut Table, key: &Key, item: Item) {
    if item.as_str() != Some("bar") {
        keep(table, &renamed(key, "module"), item);
    }
}

/// `key` under another name, in the same place and with the same comments.
pub(super) fn renamed(key: &Key, name: &str) -> Key {
    let mut renamed = Key::new(name);
    *renamed.leaf_decor_mut() = key.leaf_decor().clone();
    *renamed.dotted_decor_mut() = key.dotted_decor().clone();
    renamed
}

/// The rule `[root.unfocused]` becomes: its `height` as `size` and its margin, for a monitor
/// without focus.
fn unfocused_rule(item: Item, notes: &mut Vec<String>) -> Result<Table, MigrateError> {
    let mut rule = item
        .into_table()
        .map_err(|_| MigrateError::NotATable("root.unfocused"))?;
    rule.set_dotted(false);
    let entries = take_entries(&mut rule);
    rule.insert("focused", value(false));
    for (key, item) in entries {
        match key.get() {
            "height" => keep(&mut rule, &renamed(&key, "size"), item),
            "margin" => keep(&mut rule, &key, item),
            "vertical_alignment" => notes.push(dropped("vertical_alignment", "[root.unfocused]")),
            other => notes.push(dropped(other, "[root.unfocused]")),
        }
    }
    Ok(rule)
}
