//! The text rewrite of a config: `[root]` and `[bar.<name>]` into `[surface.<name>]`, and the
//! old names into the new ones, on a `toml_edit` document so comments, blank lines and the order
//! of every key survive.

use super::entries::Entries;
use super::error::MigrateError;
use super::popup::rename_embed;
use super::{renames, surfaces, verify};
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

/// `text` with `[root]` and `[bar.*]` rewritten as `[surface.*]` and the old names as the new
/// ones, or `None` when it has nothing to rewrite.
///
/// # Errors
///
/// Returns [`MigrateError::NotToml`] for text that is not TOML, [`MigrateError::RootWithBars`] for
/// a file with `[root]` and `[bar.*]` or `[surface.*]`, [`MigrateError::NotATable`] for a `[root]` that is not a
/// table, [`MigrateError::PaintAndEmbed`] for a popup table with both `paint` and `embed`, and
/// [`MigrateError::Invalid`] for bars that do not load.
pub(super) fn rewrite(text: &str) -> Result<Option<Migration>, MigrateError> {
    let mut document = text
        .parse::<DocumentMut>()
        .map_err(|error| MigrateError::NotToml(error.to_string()))?;
    let written = document.to_string();
    let mut notes = Vec::new();
    migrate_root(&mut document, &mut notes)?;
    rename_embed(&mut document)?;
    migrate_bars(&mut document)?;
    renames::migrate(&mut document, &mut notes);
    let text = document.to_string();
    Ok((text != written).then_some(Migration { text, notes }))
}

/// Rewrites the `[bar.*]` of `document`, whose keys the loader reads first.
fn migrate_bars(document: &mut DocumentMut) -> Result<(), MigrateError> {
    if !document.contains_key("bar") {
        return Ok(());
    }
    let bars = verify::bars_of(&document.to_string()).map_err(MigrateError::Invalid)?;
    surfaces::migrate(document, &bars);
    Ok(())
}

/// Rewrites `[root]` of `document` as `[bar.main]`, which [`migrate_bars`] takes on.
fn migrate_root(document: &mut DocumentMut, notes: &mut Vec<String>) -> Result<(), MigrateError> {
    let Some(root) = document.remove("root") else {
        return Ok(());
    };
    if document.contains_key("bar") || document.contains_key("surface") {
        return Err(MigrateError::RootWithBars);
    }
    let main = bar_main(root, notes)?;
    let mut bar = Table::new();
    bar.set_implicit(true);
    bar.insert("main", Item::Table(main));
    document.insert("bar", Item::Table(bar));
    Ok(())
}

/// The `[bar.main]` table `root` becomes, which keeps the comments and the place of `[root]`.
fn bar_main(root: Item, notes: &mut Vec<String>) -> Result<Table, MigrateError> {
    let mut main = root
        .into_table()
        .map_err(|_| MigrateError::NotATable("root"))?;
    main.set_dotted(false);
    let entries = main.take();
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
    let entries = rule.take();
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
