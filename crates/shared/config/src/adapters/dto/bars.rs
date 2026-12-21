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
        match table.into_domain(&name) {
            Ok(bar) => {
                let layered = bar.animation().merged_over(animation);
                valid.push(bar.with_animation(layered));
            }
            Err(found) => errors.extend(found),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let bars = BarsConfig::new(valid);
    for bar in bars.iter() {
        log_if_not_drawn(bar.name(), bars.running().name());
    }
    Ok(bars)
}

/// Logs that bar `name` is not drawn, when it is not the `running` one.
fn log_if_not_drawn(name: &BarName, running: &BarName) {
    if name != running {
        log_not_drawn(name, running);
    }
}

/// Logs that bar `name` is parsed and validated but not drawn, as only `running` is yet.
///
/// Out of line to keep its caller under `cognitive_complexity`.
fn log_not_drawn(name: &BarName, running: &BarName) {
    let (name, running) = (name.as_str(), running.as_str());
    info!("bar \"{name}\" is parsed but not drawn yet: only bar \"{running}\" is");
}

/// The error of the top-level `[animation]` table, when it has one.
pub(super) fn root_animation_error(animation: &ModuleOptions) -> Option<BarConfigError> {
    AnimationConfig::from_options(animation)
        .err()
        .map(BarConfigError::InvalidRootAnimation)
}
