//! Serde shape of the top level of `config.toml`, converting into the domain `Config`, plus the
//! defaults and JSON helpers the other DTOs share.
use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use crate::domain::{self, BarConfigError};
use crate::ports::FontValidatorPort;
use cranky_primitives::{DynamicValue, ModuleOptions};

use super::bar::BarConfigDto;
use super::bars::{into_bars, root_animation_error};
use super::module::ModulesConfigDto;
use super::style::{PopupConfigDto, RenderingModeDto, TooltipConfigDto};

/// The `config.toml` document as it is read, before it becomes a `Config`.
#[derive(Debug, Deserialize, Default)]
pub struct ConfigDto {
    /// The removed `[root]` table: only its presence is read, to fail the load naming the migration.
    root: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    bar: BTreeMap<String, BarConfigDto>,
    #[serde(default)]
    modules: ModulesConfigDto,
    #[serde(default)]
    rendering: RenderingModeDto,
    #[serde(default)]
    resolution: domain::ResolutionConfig,
    #[serde(default)]
    metrics: crate::domain::MetricsConfig,
    #[serde(default)]
    tooltip: TooltipConfigDto,
    #[serde(default)]
    popup: PopupConfigDto,
    #[serde(default)]
    stats: domain::StatsConfig,
    #[serde(default)]
    animation: HashMap<String, serde_json::Value>,
}

impl ConfigDto {
    /// The configuration this document describes, with every missing table at its default.
    ///
    /// # Errors
    ///
    /// Every rule the bars break (see [`domain::BarConfigError`]), all of them, not the first.
    pub fn into_domain<V: FontValidatorPort>(
        self,
        _validator: &V,
    ) -> Result<domain::Config, Vec<domain::BarConfigError>> {
        let animation = json_map_to_options(self.animation);
        let popup = popup_of(self.popup);
        let late = late_errors(&animation, &popup);
        let bars = into_bars(self.root, self.bar, &animation).map_err(|mut errors| {
            errors.extend(late.clone());
            errors
        })?;
        let (Ok(popup), true) = (popup, late.is_empty()) else {
            return Err(late);
        };
        let modules = self.modules.into_domain();
        let rendering = self.rendering.into_domain();
        let tooltip = self.tooltip.into_domain();

        Ok(domain::Config::default()
            .with_bars(bars)
            .with_modules(modules)
            .with_rendering(rendering)
            .with_resolution(self.resolution)
            .with_metrics(self.metrics)
            .with_tooltip(tooltip)
            .with_popup(popup)
            .with_stats(self.stats))
    }
}

/// The `[popup]` table as the domain config, or the error of setting `paint` and `embed` both.
fn popup_of(popup: PopupConfigDto) -> Result<domain::PopupConfig, BarConfigError> {
    popup
        .into_domain()
        .map_err(|_| BarConfigError::PopupPaintAndEmbed {
            table: "[popup]".to_owned(),
        })
}

/// The errors of the tables read after the bars: the root `[animation]` and `[popup]`.
fn late_errors(
    animation: &ModuleOptions,
    popup: &Result<domain::PopupConfig, BarConfigError>,
) -> Vec<BarConfigError> {
    let mut errors: Vec<_> = root_animation_error(animation).into_iter().collect();
    errors.extend(popup.as_ref().err().cloned());
    errors
}

pub(super) const fn default_true() -> bool {
    true
}

pub(super) const fn default_timebased_duration_ms() -> u64 {
    100
}

pub(super) fn json_value_to_dynamic(json_value: serde_json::Value) -> DynamicValue {
    match json_value {
        serde_json::Value::Null => DynamicValue::Null,
        serde_json::Value::Bool(boolean) => DynamicValue::Bool(boolean),
        serde_json::Value::Number(number) => DynamicValue::Number(number.as_f64().unwrap_or(0.0)),
        serde_json::Value::String(text) => DynamicValue::String(text),
        serde_json::Value::Array(arr) => {
            DynamicValue::Array(arr.into_iter().map(json_value_to_dynamic).collect())
        }
        serde_json::Value::Object(map) => DynamicValue::Map(
            map.into_iter()
                .map(|(key, value)| (key, json_value_to_dynamic(value)))
                .collect(),
        ),
    }
}

pub(super) fn json_map_to_options(map: HashMap<String, serde_json::Value>) -> ModuleOptions {
    ModuleOptions::new(
        map.into_iter()
            .map(|(key, value)| (key, json_value_to_dynamic(value)))
            .collect(),
    )
}
