//! The keys the schema still reads under a name that is going away, found in the raw document so
//! the warning can name the table they are in.

use toml::{Table, Value};
use tracing::warn;

/// The release that removes the deprecated keys.
const REMOVED_IN: &str = "v0.21.0";

/// A deprecated key found in a document, with the key that replaces it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Deprecated {
    path: String,
    replacement: &'static str,
}

/// Every `embed` a popup table of `content` sets: `[popup]`, `[bar.<name>.popup]` and the popup of
/// a `[[bar.<name>.rule]]`. Text that is not a TOML table has none.
pub(super) fn find(content: &str) -> Vec<Deprecated> {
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

/// The deprecated keys of the popup of bar `name` and of the popup of each of its rules.
fn bar_popups(name: &str, bar: &Value, found: &mut Vec<Deprecated>) {
    popup_embed(bar.get("popup"), &format!("bar.{name}.popup"), found);
    let Some(Value::Array(rules)) = bar.get("rule") else {
        return;
    };
    for (index, rule) in rules.iter().enumerate() {
        let table = format!("bar.{name}.rule[{index}].popup");
        popup_embed(rule.get("popup"), &table, found);
    }
}

/// Records `embed` of the popup table `popup`, named `table`, when it sets one.
fn popup_embed(popup: Option<&Value>, table: &str, found: &mut Vec<Deprecated>) {
    if popup.and_then(|popup| popup.get("embed")).is_some() {
        found.push(Deprecated {
            path: format!("{table}.embed"),
            replacement: "paint",
        });
    }
}

/// Logs that `key` of the config `source` is deprecated.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
pub(super) fn log(key: &Deprecated, source: &str) {
    let Deprecated { path, replacement } = key;
    warn!(
        "`{path}` in {source} is deprecated, use `{replacement}` instead (removed in {REMOVED_IN}); \
         `cranky config migrate` rewrites it"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(content: &str) -> Vec<String> {
        find(content).into_iter().map(|key| key.path).collect()
    }

    #[test]
    fn test_every_popup_table_that_sets_embed_is_found() {
        let content = "[popup]\nembed = \"subsurface\"\n[bar.main.popup]\nembed = \"composite\"\n\
                       [[bar.main.rule]]\nmonitors = [\"DP-1\"]\npopup = { embed = \"subsurface\" }\n";
        assert_eq!(
            paths(content),
            [
                "popup.embed",
                "bar.main.popup.embed",
                "bar.main.rule[0].popup.embed"
            ]
        );
    }

    #[test]
    fn test_paint_and_unrelated_embed_keys_are_not_deprecated() {
        let content = "[popup]\npaint = \"composite\"\n[bar.main]\nembed = 1\n\
                       [bar.main.options]\nembed = true\n";
        assert_eq!(paths(content), Vec::<String>::new());
    }

    #[test]
    fn test_text_that_is_not_toml_has_none() {
        assert_eq!(paths("not toml @#"), Vec::<String>::new());
    }
}
