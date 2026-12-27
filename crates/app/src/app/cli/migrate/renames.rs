//! The old names inside the surface tables and their rules: `click_other_bar` in `dismiss`, and
//! the `bar` option of the `drawer_toggle` module, wherever its options are written.

use super::entries::{Entries, edit_each, edit_key, edit_rules, table_of};
use super::rewrite::renamed;
use toml_edit::{DocumentMut, Item, Value};

/// Renames every old name of `document`, adding to `notes` what it had to drop.
pub(super) fn migrate(document: &mut DocumentMut, notes: &mut Vec<String>) {
    let root = document.as_table_mut();
    edit_key(root, "modules", |modules| {
        drawer_toggle(modules, ("[modules.drawer_toggle]", notes));
    });
    edit_key(root, "surface", |surfaces| in_surfaces(surfaces, notes));
}

/// The renames in each of `surfaces`.
fn in_surfaces(surfaces: &mut Item, notes: &mut Vec<String>) {
    let Some(surfaces) = table_of(surfaces) else {
        return;
    };
    edit_each(surfaces, |name, surface| {
        if let Some(surface) = table_of(surface) {
            in_surface(surface, (name.get(), notes));
        }
    });
}

/// The renames in the surface `name` and in each of its rules.
fn in_surface(table: &mut dyn Entries, (name, notes): (&str, &mut Vec<String>)) {
    in_table(table, (&format!("surface \"{name}\""), notes));
    edit_key(table, "rule", |rules| {
        edit_rules(rules, |index, rule| {
            let number = index.saturating_add(1);
            let label = format!("rule {number} of surface \"{name}\"");
            in_table(rule, (&label, notes));
        });
    });
}

/// The renames in the `dismiss` and the module options of `table`.
fn in_table(table: &mut dyn Entries, (label, notes): (&str, &mut Vec<String>)) {
    edit_key(table, "dismiss", dismiss);
    edit_key(table, "modules", |modules| {
        drawer_toggle(modules, (label, notes));
    });
}

/// `click_other_bar` as `click_other_surface`.
fn dismiss(list: &mut Item) {
    let Some(list) = list.as_array_mut() else {
        return;
    };
    for trigger in list.iter_mut() {
        if trigger.as_str() == Some("click_other_bar") {
            let decor = trigger.decor().clone();
            *trigger = Value::from("click_other_surface");
            *trigger.decor_mut() = decor;
        }
    }
}

/// The `bar` option of `drawer_toggle` in `modules` as `surface`, which wins when both are set.
fn drawer_toggle(modules: &mut Item, (label, notes): (&str, &mut Vec<String>)) {
    let Some(modules) = table_of(modules) else {
        return;
    };
    edit_key(modules, "drawer_toggle", |options| {
        let Some(options) = table_of(options) else {
            return;
        };
        let entries = options.take();
        let both = entries.iter().any(|(key, _)| key.get() == "surface");
        for (key, item) in entries {
            match key.get() {
                "bar" if both => notes.push(format!(
                    "note: `bar` of the drawer_toggle options of {label} was removed: `surface` wins"
                )),
                "bar" => options.put(&renamed(&key, "surface"), item),
                _ => options.put(&key, item),
            }
        }
    });
}
