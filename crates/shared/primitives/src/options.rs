use super::dynamic::DynamicValue;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Encapsulated options map passed to module instances
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModuleOptions(HashMap<String, DynamicValue>);

impl ModuleOptions {
    /// Wraps the options a module was given.
    #[must_use]
    pub const fn new(map: HashMap<String, DynamicValue>) -> Self {
        Self(map)
    }

    /// Whether no option was given.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// These options laid over `base`, the keys of `self` winning: tables merge recursively, and a
    /// list, a scalar or a null replaces the one below it.
    #[must_use]
    pub fn merged_over(&self, base: &Self) -> Self {
        let mut merged = base.0.clone();
        for (key, value) in &self.0 {
            let layered = base
                .0
                .get(key)
                .map_or_else(|| value.clone(), |lower| value.merged_over(lower));
            merged.insert(key.clone(), layered);
        }
        Self(merged)
    }

    /// The names of the options given.
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }

    /// The option named `key`, or `None` when none was given.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&DynamicValue> {
        self.0.get(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(entries: Vec<(&str, DynamicValue)>) -> DynamicValue {
        DynamicValue::Map(
            entries
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    fn options(entries: Vec<(&str, DynamicValue)>) -> ModuleOptions {
        let DynamicValue::Map(table) = map(entries) else {
            return ModuleOptions::default();
        };
        ModuleOptions::new(table)
    }

    fn list(items: &[&str]) -> DynamicValue {
        DynamicValue::Array(items.iter().map(|item| DynamicValue::from(*item)).collect())
    }

    #[test]
    fn keys_of_both_layers_are_kept_and_the_top_wins() {
        let base = options(vec![("a", DynamicValue::Number(1.0)), ("b", "low".into())]);
        let top = options(vec![("b", "high".into()), ("c", "new".into())]);
        let merged = top.merged_over(&base);
        assert_eq!(merged.get("a"), Some(&DynamicValue::Number(1.0)));
        assert_eq!(merged.get("b"), Some(&DynamicValue::from("high")));
        assert_eq!(merged.get("c"), Some(&DynamicValue::from("new")));
    }

    #[test]
    fn tables_merge_recursively() {
        let base = options(vec![(
            "inner",
            map(vec![("keep", "base".into()), ("over", "base".into())]),
        )]);
        let top = options(vec![("inner", map(vec![("over", "top".into())]))]);
        let merged = top.merged_over(&base);
        assert_eq!(
            merged.get("inner"),
            Some(&map(vec![("keep", "base".into()), ("over", "top".into())]))
        );
    }

    #[test]
    fn a_list_replaces_instead_of_concatenating() {
        let base = options(vec![("left", list(&["clock", "mpris"]))]);
        let top = options(vec![("left", list(&["workspace"]))]);
        assert_eq!(
            top.merged_over(&base).get("left"),
            Some(&list(&["workspace"]))
        );
    }

    #[test]
    fn a_null_replaces_the_lower_value() {
        let base = options(vec![("format", "24h".into())]);
        let top = options(vec![("format", DynamicValue::Null)]);
        assert_eq!(
            top.merged_over(&base).get("format"),
            Some(&DynamicValue::Null)
        );
    }

    #[test]
    fn a_table_over_a_scalar_replaces_it() {
        let base = options(vec![("x", "scalar".into())]);
        let top = options(vec![("x", map(vec![("k", "v".into())]))]);
        assert_eq!(
            top.merged_over(&base).get("x"),
            Some(&map(vec![("k", "v".into())]))
        );
    }

    #[test]
    fn empty_layers_leave_the_other_untouched() {
        let layer = options(vec![("a", "1".into())]);
        assert_eq!(layer.merged_over(&ModuleOptions::default()), layer);
        assert_eq!(ModuleOptions::default().merged_over(&layer), layer);
    }
}
