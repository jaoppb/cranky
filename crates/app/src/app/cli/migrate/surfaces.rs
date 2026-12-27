//! Every `[bar.<name>]` table rewritten as `[surface.<name>]`, in its place in the file.

use super::entries::{Entries, edit_each, edit_key, edit_rules, table_of};
use super::placement::{self, Plan, Turning};
use super::rewrite::renamed;
use cranky_config::domain::{BarConfig, BarName, BarsConfig};
use toml_edit::{DocumentMut, Item, Key};

/// Moves every `[bar.<name>]` of `document` to `[surface.<name>]`, placed as `bars`, what the
/// document loads as, says.
pub(super) fn migrate(document: &mut DocumentMut, bars: &BarsConfig) {
    let Some(mut tables) = document.get("bar").cloned() else {
        return;
    };
    if let Some(tables) = table_of(&mut tables) {
        edit_each(tables, |name, table| surface(bars, name, table));
    }
    if document.contains_key("surface") {
        merge(document, &mut tables);
    } else {
        rename(document.as_table_mut(), &tables);
    }
}

/// Rewrites the table of the bar `name` in the surface spelling.
fn surface(bars: &BarsConfig, name: &Key, table: &mut Item) {
    let bar = BarName::new(name.get())
        .ok()
        .and_then(|name| bars.get(&name));
    let (Some(bar), Some(table)) = (bar, table_of(table)) else {
        return;
    };
    let turning = turning(bar);
    edit_key(table, "rule", |rules| {
        edit_rules(rules, |index, rule| {
            rewrite_rule((bar, turning), index, rule);
        });
    });
    placement::rewrite(table, &Plan::of_bar(bar.placement()));
}

fn turning(bar: &BarConfig) -> Turning {
    let turns = bar.rules().iter().any(|rule| {
        let alone = rule.overrides().apply_to(bar.clone());
        alone.placement().orientation() != bar.placement().orientation()
    });
    if turns {
        Turning::Somewhere
    } else {
        Turning::Never
    }
}

/// Rewrites the rule at `index` of `bar`.
fn rewrite_rule((bar, turning): (&BarConfig, Turning), index: usize, table: &mut dyn Entries) {
    let Some(rule) = bar.rules().get(index) else {
        return;
    };
    let mut set = Vec::new();
    edit_each(table, |key, _| set.push(key.get().to_owned()));
    let alone = rule.overrides().apply_to(bar.clone());
    let plan = Plan::of_rule(&set, (bar.placement(), alone.placement()), turning);
    placement::rewrite(table, &plan);
}

/// `[bar]` under the name `surface`, where it was.
fn rename(root: &mut dyn Entries, tables: &Item) {
    for (key, item) in root.take() {
        if key.get() == "bar" {
            root.put(&renamed(&key, "surface"), tables.clone());
        } else {
            root.put(&key, item);
        }
    }
}

/// Puts each of `tables` in the `[surface]` the document already has.
fn merge(document: &mut DocumentMut, tables: &mut Item) {
    document.remove("bar");
    let Some(surfaces) = document.get_mut("surface").and_then(table_of) else {
        return;
    };
    for (key, item) in table_of(tables).map_or_default(Entries::take) {
        surfaces.put(&key, item);
    }
}
