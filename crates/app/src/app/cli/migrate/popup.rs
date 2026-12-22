//! The rename of the popup's deprecated `embed` key to `paint`, in `[popup]`, `[bar.<name>.popup]`
//! and the popup of a `[[bar.<name>.rule]]`, whatever form the table is written in.

use super::error::MigrateError;
use super::rewrite::renamed;
use toml_edit::{DocumentMut, InlineTable, Item, Table, TableLike, Value};

/// Renames `embed` to `paint` in every popup table of `document`, keeping comments and the order
/// of the keys; `true` when it renamed one.
///
/// # Errors
///
/// Returns [`MigrateError::PaintAndEmbed`] for a popup table that sets both keys.
pub(super) fn rename_embed(document: &mut DocumentMut) -> Result<bool, MigrateError> {
    let mut found = rename_in(document.get_mut("popup"), "[popup]")?;
    let Some(bars) = document.get_mut("bar").and_then(Item::as_table_like_mut) else {
        return Ok(found);
    };
    for (name, bar) in bars.iter_mut() {
        found |= rename_in_bar(name.get(), bar)?;
    }
    Ok(found)
}

/// The renames in the popup of bar `name` and in the popup of each of its rules.
fn rename_in_bar(name: &str, bar: &mut Item) -> Result<bool, MigrateError> {
    let Some(bar) = bar.as_table_like_mut() else {
        return Ok(false);
    };
    let found = rename_in(bar.get_mut("popup"), &format!("[bar.{name}.popup]"))?;
    let label = format!("the popup of a rule of bar \"{name}\"");
    Ok(rename_in_rules(bar.get_mut("rule"), &label)? | found)
}

/// The renames in the popup of each of `rules`, written as `[[rule]]` tables or as an array.
fn rename_in_rules(rules: Option<&mut Item>, label: &str) -> Result<bool, MigrateError> {
    let Some(rules) = rules else {
        return Ok(false);
    };
    let mut found = false;
    if let Some(tables) = rules.as_array_of_tables_mut() {
        for rule in tables.iter_mut() {
            found |= rename_in(rule.get_mut("popup"), label)?;
        }
    }
    if let Some(array) = rules.as_array_mut() {
        for rule in array.iter_mut().filter_map(Value::as_inline_table_mut) {
            found |= rename_in_inline_rule(rule, label)?;
        }
    }
    Ok(found)
}

/// The rename in the popup of a rule written as an inline table.
fn rename_in_inline_rule(rule: &mut InlineTable, label: &str) -> Result<bool, MigrateError> {
    let Some(popup) = rule.get_mut("popup").and_then(Value::as_inline_table_mut) else {
        return Ok(false);
    };
    rename_checked(popup, label, rename_inline)
}

/// Renames `embed` in the popup table `popup`, called `label` in an error, when there is one.
fn rename_in(popup: Option<&mut Item>, label: &str) -> Result<bool, MigrateError> {
    let Some(popup) = popup else {
        return Ok(false);
    };
    if let Some(table) = popup.as_table_mut() {
        return rename_checked(table, label, rename_table);
    }
    let Some(table) = popup.as_inline_table_mut() else {
        return Ok(false);
    };
    rename_checked(table, label, rename_inline)
}

/// Runs `rename` on `table` unless it sets both `paint` and `embed`.
fn rename_checked<T: TableLike + ?Sized>(
    table: &mut T,
    label: &str,
    rename: fn(&mut T),
) -> Result<bool, MigrateError> {
    if !table.contains_key("embed") {
        return Ok(false);
    }
    if table.contains_key("paint") {
        return Err(MigrateError::PaintAndEmbed(label.to_owned()));
    }
    rename(table);
    Ok(true)
}

/// Puts every key of `table` back in its place, `embed` under the name `paint`.
fn rename_table(table: &mut Table) {
    let names: Vec<String> = table.iter().map(|(name, _)| name.to_owned()).collect();
    for name in names {
        let Some((key, item)) = table.remove_entry(&name) else {
            continue;
        };
        let key = if key.get() == "embed" {
            renamed(&key, "paint")
        } else {
            key
        };
        table.insert_formatted(&key, item);
    }
}

/// Puts every key of the inline `table` back in its place, `embed` under the name `paint`.
fn rename_inline(table: &mut InlineTable) {
    let names: Vec<String> = table.iter().map(|(name, _)| name.to_owned()).collect();
    for name in names {
        let Some((key, value)) = table.remove_entry(&name) else {
            continue;
        };
        let key = if key.get() == "embed" {
            renamed(&key, "paint")
        } else {
            key
        };
        table.insert_formatted(&key, value);
    }
}
