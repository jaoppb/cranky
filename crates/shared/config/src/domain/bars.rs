//! The named bars of a configuration.
use std::collections::BTreeMap;

use super::bar::BarConfig;
use super::bar_types::BarName;

/// Every bar `config.toml` declares, by name; never empty.
#[derive(Debug, Clone, PartialEq)]
pub struct BarsConfig {
    bars: BTreeMap<BarName, BarConfig>,
    running: BarConfig,
}

impl Default for BarsConfig {
    fn default() -> Self {
        let main = BarConfig::default();
        Self {
            bars: BTreeMap::from([(main.name().clone(), main.clone())]),
            running: main,
        }
    }
}

impl BarsConfig {
    /// The bars as given, sorted by name; `main` with its defaults when there are none, and the
    /// last of two with one name.
    #[must_use]
    pub fn new(bars: Vec<BarConfig>) -> Self {
        let bars: BTreeMap<_, _> = bars
            .into_iter()
            .map(|bar| (bar.name().clone(), bar))
            .collect();
        if bars.is_empty() {
            return Self::default();
        }
        let running = bars
            .values()
            .min_by_key(|bar| bar.order())
            .cloned()
            .unwrap_or_default();
        Self { bars, running }
    }

    /// The bar called `name`.
    #[must_use]
    pub fn get(&self, name: &BarName) -> Option<&BarConfig> {
        self.bars.get(name)
    }

    /// The bars, sorted by name.
    pub fn iter(&self) -> impl Iterator<Item = &BarConfig> {
        self.bars.values()
    }

    /// The bars in the order they are opened on an output: ascending `order`, ties by name.
    #[must_use]
    pub fn in_creation_order(&self) -> Vec<&BarConfig> {
        let mut bars: Vec<&BarConfig> = self.bars.values().collect();
        bars.sort_by_key(|bar| bar.order());
        bars
    }

    /// The bar the running surface is built from until bars run side by side: the first by
    /// `order`, then by name.
    #[must_use]
    pub const fn running(&self) -> &BarConfig {
        &self.running
    }
}

impl BarsConfig {
    /// Whether `other` declares the same bars, each one the same bar (see
    /// [`BarConfig::is_same_bar_as`]).
    #[must_use]
    pub fn is_same_as(&self, other: &Self) -> bool {
        self.bars.len() == other.bars.len()
            && self
                .iter()
                .zip(other.iter())
                .all(|(bar, twin)| bar.is_same_bar_as(twin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{BarSize, RootConfig};
    use cranky_primitives::geometry::BarHeight;

    fn bar(name: &str, order: i32) -> BarConfig {
        BarConfig::named(BarName::new(name).expect("valid name")).with_order(order)
    }

    fn running_of(bars: Vec<BarConfig>) -> String {
        BarsConfig::new(bars).running().name().as_str().to_string()
    }

    #[test]
    fn test_running_is_the_lowest_order() {
        let bars = vec![bar("aaa", 2), bar("main", 1), bar("zzz", 0)];
        assert_eq!(running_of(bars), "zzz");
    }

    #[test]
    fn test_running_breaks_an_order_tie_by_name() {
        let bars = vec![bar("zeta", 0), bar("main", 0), bar("alpha", 0)];
        assert_eq!(running_of(bars), "alpha");
    }

    #[test]
    fn test_creation_order_is_ascending_order_then_name() {
        let config = BarsConfig::new(vec![
            bar("zeta", 0),
            bar("alpha", 1),
            bar("beta", 0),
            bar("low", -1),
        ]);
        let names: Vec<&str> = config
            .in_creation_order()
            .iter()
            .map(|bar| bar.name().as_str())
            .collect();
        assert_eq!(names, ["low", "beta", "zeta", "alpha"]);
    }

    #[test]
    fn test_running_is_main_for_the_default_config() {
        assert_eq!(BarsConfig::default().running().name(), &BarName::main());
    }

    #[test]
    fn test_a_root_bar_is_the_same_as_its_bar_main_and_not_as_another() {
        let root = RootConfig::default().with_height(BarHeight::new(40));
        let from_root = BarsConfig::new(vec![BarConfig::from_root(root)]);
        let declared = BarsConfig::new(vec![BarConfig::default().with_size(BarSize::Pixels(40))]);
        let other = BarsConfig::new(vec![BarConfig::default().with_size(BarSize::Pixels(41))]);

        assert_ne!(
            from_root, declared,
            "the legacy root is what tells them apart"
        );
        assert!(from_root.is_same_as(&declared));
        assert!(!from_root.is_same_as(&other));
        assert!(!from_root.is_same_as(&BarsConfig::new(vec![bar("main", 0), bar("side", 0)])));
    }
}
