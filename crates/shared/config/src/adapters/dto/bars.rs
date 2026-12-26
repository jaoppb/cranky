//! Turns the `[surface.<name>]` and `[bar.<name>]` tables into the domain surfaces.
use std::collections::BTreeMap;

use serde::de::IgnoredAny;

use crate::domain::{AnimationConfig, BarConfig, BarConfigError, BarsConfig};
use cranky_primitives::ModuleOptions;

use super::bar::BarConfigDto;
use super::spelling::Spelling;

/// The two tables a document declares its surfaces in.
pub(super) struct Tables {
    /// `[surface.<name>]`.
    surface: BTreeMap<String, BarConfigDto>,
    /// `[bar.<name>]`, deprecated.
    bar: BTreeMap<String, BarConfigDto>,
}

impl Tables {
    /// The `[surface.<name>]` and `[bar.<name>]` tables of a document.
    pub(super) const fn new(
        surface: BTreeMap<String, BarConfigDto>,
        bar: BTreeMap<String, BarConfigDto>,
    ) -> Self {
        Self { surface, bar }
    }
}

/// The surfaces of a document: the validated `[surface.<name>]` and `[bar.<name>]` tables, or
/// the default bar `main` when it has neither.
///
/// # Errors
///
/// Every rule any table breaks, a name in both tables, and a `[root]` table, which is no
/// longer read.
pub(super) fn into_bars(
    root: Option<IgnoredAny>,
    tables: Tables,
    animation: &ModuleOptions,
) -> Result<BarsConfig, Vec<BarConfigError>> {
    let mut errors: Vec<BarConfigError> = root
        .map(|_| BarConfigError::RootRemoved)
        .into_iter()
        .collect();
    errors.extend(shared_names(&tables));
    match declared_bars(tables, animation) {
        Ok(bars) if errors.is_empty() => return Ok(bars),
        Ok(_) => {}
        Err(found) => errors.extend(found),
    }
    Err(errors)
}

/// One error for each name that is in both tables.
fn shared_names(tables: &Tables) -> Vec<BarConfigError> {
    tables
        .bar
        .keys()
        .filter(|name| tables.surface.contains_key(*name))
        .map(|name| BarConfigError::DuplicateName { name: name.clone() })
        .collect()
}

/// The surfaces of the tables, every error of every table collected.
fn declared_bars(
    tables: Tables,
    animation: &ModuleOptions,
) -> Result<BarsConfig, Vec<BarConfigError>> {
    let mut errors = Vec::new();
    let bars = converted(tables.bar, Spelling::Bar, &mut errors);
    let deprecated = bars.iter().map(|bar| bar.name().clone()).collect();
    let mut valid = converted(tables.surface, Spelling::Surface, &mut errors);
    if !errors.is_empty() {
        return Err(errors);
    }
    valid.extend(bars);
    let layered = valid.into_iter().map(|bar| {
        let merged = bar.animation().merged_over(animation);
        bar.with_animation(merged)
    });
    Ok(BarsConfig::new(layered.collect()).with_deprecated(deprecated))
}

/// The surfaces of `tables`, written as `spelling`, recording what is wrong with the others.
fn converted(
    tables: BTreeMap<String, BarConfigDto>,
    spelling: Spelling,
    errors: &mut Vec<BarConfigError>,
) -> Vec<BarConfig> {
    let mut valid = Vec::new();
    for (name, table) in tables {
        match table.into_domain(&name, spelling) {
            Ok(bar) => valid.push(bar),
            Err(found) => errors.extend(found),
        }
    }
    valid
}

/// The error of the top-level `[animation]` table, when it has one.
pub(super) fn root_animation_error(animation: &ModuleOptions) -> Option<BarConfigError> {
    AnimationConfig::from_options(animation)
        .err()
        .map(BarConfigError::InvalidRootAnimation)
}
