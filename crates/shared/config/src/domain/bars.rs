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
            .get(&BarName::main())
            .or_else(|| bars.values().next())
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

    /// The bar the running surface is built from until bars run side by side: `main`, else the
    /// first by name.
    #[must_use]
    pub const fn running(&self) -> &BarConfig {
        &self.running
    }
}
