//! Serde shape of the top level of `config.toml` and of its `[root]` table, converting into the
//! domain `Config` and `RootConfig`, plus the defaults and JSON helpers the other DTOs share.
use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use crate::domain::{self, BarOverrides, BarRule, BarSize};
use crate::ports::FontValidatorPort;
use cranky_primitives::geometry::BarHeight;
use cranky_primitives::{DynamicValue, ModuleName, ModuleOptions, MonitorFocus};

use super::bar::BarConfigDto;
use super::bars::{into_bars, root_animation_error};
use super::margin::{MarginConfigDto, PartialMarginConfigDto};
use super::module::ModulesConfigDto;
use super::style::{PopupConfigDto, RenderingModeDto, TooltipConfigDto};

/// The `config.toml` document as it is read, before it becomes a `Config`.
#[derive(Debug, Deserialize, Default)]
pub struct ConfigDto {
    root: Option<RootConfigDto>,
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
        let bars = into_bars(self.root, self.bar, &animation).map_err(|mut errors| {
            errors.extend(root_animation_error(&animation));
            errors
        })?;
        if let Some(error) = root_animation_error(&animation) {
            return Err(vec![error]);
        }
        let modules = self.modules.into_domain();
        let rendering = self.rendering.into_domain();
        let tooltip = self.tooltip.into_domain();
        let popup = self.popup.into_domain();

        Ok(domain::Config::default()
            .with_bars(bars)
            .with_modules(modules)
            .with_rendering(rendering)
            .with_resolution(self.resolution)
            .with_metrics(self.metrics)
            .with_tooltip(tooltip)
            .with_popup(popup))
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct RootConfigDto {
    #[serde(default = "default_root_name")]
    name: String,
    #[serde(default = "default_height")]
    height: u32,
    #[serde(default)]
    vertical_alignment: VerticalAlignmentDto,
    #[serde(default)]
    margin: MarginConfigDto,
    #[serde(default)]
    unfocused: Option<PartialRootConfigDto>,
    #[serde(flatten)]
    options: HashMap<String, serde_json::Value>,
}

impl Default for RootConfigDto {
    fn default() -> Self {
        Self {
            name: default_root_name(),
            height: default_height(),
            vertical_alignment: VerticalAlignmentDto::default(),
            margin: MarginConfigDto::default(),
            unfocused: None,
            options: HashMap::new(),
        }
    }
}

impl RootConfigDto {
    #[must_use]
    pub(crate) fn into_domain(self) -> domain::RootConfig {
        domain::RootConfig::default()
            .with_name(ModuleName::new(self.name))
            .with_height(BarHeight::new(self.height))
            .with_vertical_alignment(self.vertical_alignment.into_domain())
            .with_margin(self.margin.into_domain())
            .with_options(json_map_to_options(self.options))
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum VerticalAlignmentDto {
    Top,
    #[default]
    Center,
    Bottom,
}

impl VerticalAlignmentDto {
    #[must_use]
    pub(crate) const fn into_domain(self) -> domain::VerticalAlignment {
        match self {
            Self::Top => domain::VerticalAlignment::Top,
            Self::Center => domain::VerticalAlignment::Center,
            Self::Bottom => domain::VerticalAlignment::Bottom,
        }
    }
}

/// The `[root.unfocused]` table. Its `vertical_alignment`, which nothing ever read, is still
/// accepted and ignored so an old file loads.
#[derive(Debug, Deserialize, Default)]
struct PartialRootConfigDto {
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    margin: Option<PartialMarginConfigDto>,
    /// Accepted and ignored: nothing ever read it, and an old file still loads without a warning.
    #[serde(default, rename = "vertical_alignment")]
    _vertical_alignment: Option<serde_json::Value>,
}

impl RootConfigDto {
    /// The rule `[root.unfocused]` stands for: its height as the bar's size and its margin, for a
    /// monitor without focus. `None` when the file has no such table.
    pub(super) fn unfocused_rule(&mut self) -> Option<BarRule> {
        let unfocused = self.unfocused.take()?;
        let mut overrides = BarOverrides::default();
        if let Some(height) = unfocused.height {
            overrides = overrides.with_size(BarSize::Pixels(height));
        }
        if let Some(margin) = unfocused.margin {
            overrides = overrides.with_margin(margin.into_domain());
        }
        BarRule::new(None, Some(MonitorFocus::Unfocused), overrides)
    }
}

pub(super) fn default_root_name() -> String {
    "bar".to_string()
}

pub(super) const fn default_height() -> u32 {
    30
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
