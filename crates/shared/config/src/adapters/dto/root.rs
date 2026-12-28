//! Serde shape of the top level of `config.toml`, converting into the domain `Config`, plus the
//! defaults and JSON helpers the other DTOs share.
use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use crate::domain;
use crate::ports::FontValidatorPort;
use cranky_primitives::{DynamicValue, ModuleOptions};

use super::bar::BarConfigDto;
use super::bars::{Tables, into_bars, root_animation_error};
use super::module::ModulesConfigDto;
use super::style::{PopupConfigDto, RenderingModeDto, TooltipConfigDto};

/// The `config.toml` document as it is read, before it becomes a `Config`.
#[derive(Debug, Deserialize, Default)]
pub struct ConfigDto {
    /// The removed `[root]` table: only its presence is read, to fail the load naming the migration.
    root: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    surface: BTreeMap<String, BarConfigDto>,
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
    wording: domain::Wording,
    #[serde(default)]
    notifications: domain::NotificationsConfig,
    #[serde(default)]
    mpris: domain::MprisConfig,
    #[serde(default)]
    images: domain::ImagesConfig,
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
        let popup = self.popup.into_domain();
        let late: Vec<_> = root_animation_error(&animation).into_iter().collect();
        let tables = Tables::new(self.surface, self.bar);
        let bars = into_bars(self.root, tables, &animation).map_err(|mut errors| {
            errors.extend(late.clone());
            errors
        })?;
        if !late.is_empty() {
            return Err(late);
        }
        Ok(domain::Config::default()
            .with_bars(bars)
            .with_modules(self.modules.into_domain())
            .with_rendering(self.rendering.into_domain())
            .with_resolution(self.resolution)
            .with_metrics(self.metrics)
            .with_tooltip(self.tooltip.into_domain())
            .with_popup(popup)
            .with_stats(self.stats)
            .with_wording(self.wording)
            .with_notifications(self.notifications)
            .with_mpris(self.mpris)
            .with_images(self.images))
    }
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
