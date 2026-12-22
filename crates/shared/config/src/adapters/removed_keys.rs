//! The keys the schema no longer reads and refuses, found in the raw document so the error can
//! name the table they are in.

use crate::domain::BarConfigError;
use toml::{Table, Value};

/// One error for every popup table of `content` that sets `embed`: `[popup]`,
/// `[bar.<name>.popup]` and the popup of a `[[bar.<name>.rule]]`, the rules counted from 0. Text
/// that is not a TOML table has none.
pub(super) fn find(content: &str) -> Vec<BarConfigError> {
    let Ok(document) = content.parse::<Table>() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    popup_embed(document.get("popup"), "popup", &mut found);
    let Some(Value::Table(bars)) = document.get("bar") else {
        return found;
    };
    for (name, bar) in bars {
        bar_popups(name, bar, &mut found);
    }
    found
}

/// The errors of the popup of bar `name` and of the popup of each of its rules.
fn bar_popups(name: &str, bar: &Value, found: &mut Vec<BarConfigError>) {
    popup_embed(bar.get("popup"), &format!("bar.{name}.popup"), found);
    let Some(Value::Array(rules)) = bar.get("rule") else {
        return;
    };
    for (index, rule) in rules.iter().enumerate() {
        let table = format!("bar.{name}.rule[{index}].popup");
        popup_embed(rule.get("popup"), &table, found);
    }
}

/// Records the `embed` of the popup table `popup`, named `table`, when it sets one.
fn popup_embed(popup: Option<&Value>, table: &str, found: &mut Vec<BarConfigError>) {
    let Some(popup) = popup.filter(|popup| popup.get("embed").is_some()) else {
        return;
    };
    let table = table.to_owned();
    found.push(match popup.get("paint") {
        Some(_) => BarConfigError::PopupEmbedBesidePaint { table },
        None => BarConfigError::PopupEmbedRemoved { table },
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(content: &str) -> Vec<String> {
        find(content).iter().map(ToString::to_string).collect()
    }

    fn renamed(table: &str) -> String {
        format!(
            "`{table}.embed` is no longer read: use `paint`; `cranky config migrate` rewrites it"
        )
    }

    #[test]
    fn test_embed_in_the_popup_table_is_refused() {
        assert_eq!(
            messages("[popup]\nembed = \"subsurface\"\n"),
            [renamed("popup")]
        );
    }

    #[test]
    fn test_embed_in_the_popup_table_of_a_bar_is_refused() {
        assert_eq!(
            messages("[bar.main.popup]\nembed = \"composite\"\n"),
            [renamed("bar.main.popup")]
        );
    }

    #[test]
    fn test_embed_in_the_popup_of_a_rule_is_refused_naming_the_rule_from_zero() {
        let tables = "[[bar.main.rule]]\nfocused = false\n[[bar.main.rule]]\n\
                      monitors = [\"DP-1\"]\npopup = { embed = \"subsurface\" }\n";
        let inline = "[bar.main]\nrule = [{ popup = { embed = 1 } }]\n";

        assert_eq!(messages(tables), [renamed("bar.main.rule[1].popup")]);
        assert_eq!(messages(inline), [renamed("bar.main.rule[0].popup")]);
    }

    #[test]
    fn test_every_popup_table_that_sets_embed_gets_its_own_error() {
        let content = "[popup]\nembed = \"subsurface\"\n[bar.main.popup]\nembed = \"composite\"\n\
                       [[bar.main.rule]]\nmonitors = [\"DP-1\"]\npopup = { embed = \"subsurface\" }\n";

        assert_eq!(
            messages(content),
            [
                renamed("popup"),
                renamed("bar.main.popup"),
                renamed("bar.main.rule[0].popup")
            ]
        );
    }

    #[test]
    fn test_embed_beside_paint_asks_to_remove_it_and_not_to_migrate() {
        assert_eq!(
            messages("[popup]\npaint = \"composite\"\nembed = \"composite\"\n"),
            ["`popup.embed` is no longer read: remove it, `paint` is already set"]
        );
    }

    #[test]
    fn test_paint_and_unrelated_embed_keys_are_not_refused() {
        let content = "[popup]\npaint = \"composite\"\n[bar.main]\nembed = 1\n\
                       [bar.main.options]\nembed = true\n";

        assert_eq!(find(content), []);
    }

    #[test]
    fn test_text_that_is_not_toml_has_none() {
        assert_eq!(find("not toml @#"), []);
    }
}
