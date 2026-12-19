//! Turns the `[bar.<name>]` tables into the domain bars, logging what a load changes or ignores.
use std::collections::BTreeMap;

use serde::de::IgnoredAny;
use tracing::info;

use crate::domain::{AnimationConfig, BarConfigError, BarName, BarsConfig};
use cranky_primitives::ModuleOptions;

use super::bar::BarConfigDto;

/// The bars of a document: the validated `[bar.<name>]` tables, or the default bar `main`.
///
/// # Errors
///
/// Every rule any bar breaks, and a `[root]` table, which is no longer read.
pub(super) fn into_bars(
    root: Option<IgnoredAny>,
    bars: BTreeMap<String, BarConfigDto>,
    animation: &ModuleOptions,
) -> Result<BarsConfig, Vec<BarConfigError>> {
    let declared = declared_bars(bars, animation);
    let mut errors: Vec<BarConfigError> = root
        .map(|_| BarConfigError::RootRemoved)
        .into_iter()
        .collect();
    match declared {
        Ok(bars) if errors.is_empty() => return Ok(bars),
        Ok(_) => {}
        Err(found) => errors.extend(found),
    }
    Err(errors)
}

/// The bars of the `[bar.<name>]` tables, every error of every table collected.
fn declared_bars(
    bars: BTreeMap<String, BarConfigDto>,
    animation: &ModuleOptions,
) -> Result<BarsConfig, Vec<BarConfigError>> {
    let mut errors = Vec::new();
    let mut valid = Vec::new();
    for (name, table) in bars {
        let ignored = table.keys_without_effect();
        match table.into_domain(&name) {
            Ok(bar) => {
                let layered = bar.animation().merged_over(animation);
                valid.push((bar.with_animation(layered), ignored));
            }
            Err(found) => errors.extend(found),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let bars = BarsConfig::new(valid.iter().map(|(bar, _)| bar.clone()).collect());
    for (bar, ignored) in &valid {
        log_ignored(bar.name(), bars.running().name(), ignored);
    }
    Ok(bars)
}

/// Logs the keys of bar `name` that nothing reads yet, or that the whole bar is not drawn because
/// only `running` is.
fn log_ignored(name: &BarName, running: &BarName, ignored: &[&str]) {
    if name != running {
        log_not_drawn(name, running);
    } else if !ignored.is_empty() {
        log_keys_without_effect(name, ignored);
    }
}

/// Logs that bar `name` is parsed and validated but not drawn, as only `running` is yet.
///
/// Out of line to keep its caller under `cognitive_complexity`.
fn log_not_drawn(name: &BarName, running: &BarName) {
    let (name, running) = (name.as_str(), running.as_str());
    info!("bar \"{name}\" is parsed but not drawn yet: only bar \"{running}\" is");
}

/// Logs the keys of bar `name` that the file sets and nothing reads yet.
///
/// Out of line to keep its caller under `cognitive_complexity`.
fn log_keys_without_effect(name: &BarName, keys: &[&str]) {
    info!(
        "bar \"{}\" sets keys that have no effect yet: {}",
        name.as_str(),
        keys.join(", ")
    );
}

/// The error of the top-level `[animation]` table, when it has one.
pub(super) fn root_animation_error(animation: &ModuleOptions) -> Option<BarConfigError> {
    AnimationConfig::from_options(animation)
        .err()
        .map(BarConfigError::InvalidRootAnimation)
}
