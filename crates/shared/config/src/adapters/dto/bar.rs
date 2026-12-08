//! Serde shape of one `[bar.<name>]` table, closed to the keys of a bar, and its conversion into
//! the domain `BarConfig`, which checks every value before it is built.
use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use crate::domain::{
    BarAlign, BarConfig, BarConfigError, BarLayer, BarLength, BarName, BarSize, DismissTrigger,
    Edge, Exclusivity, KeyboardMode, MonitorPatterns, PopupOverride, Visibility,
};
use cranky_primitives::ModuleName;

use super::margin::MarginConfigDto;
use super::root::json_map_to_options;
use super::rule::{RuleDto, rules_of};
use super::style::PopupOverrideDto;

pub(super) type Table = HashMap<String, serde_json::Value>;

/// A `size` or `length` as written: a number, or text such as `"auto"` or `"60%"`.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum SizeDto {
    Number(i64),
    Text(String),
}

impl SizeDto {
    fn written(&self) -> String {
        match self {
            Self::Number(number) => number.to_string(),
            Self::Text(text) => format!("\"{text}\""),
        }
    }
}

/// The `[bar.<name>]` table. An unknown key is an error, so a typo is caught and a later bar key
/// can never take over a module option: those live in `options`.
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct BarConfigDto {
    module: Option<String>,
    edge: Option<Edge>,
    size: Option<SizeDto>,
    length: Option<SizeDto>,
    align: Option<BarAlign>,
    margin: Option<MarginConfigDto>,
    layer: Option<BarLayer>,
    order: Option<i32>,
    exclusive: Option<bool>,
    visible: Option<bool>,
    keyboard: Option<KeyboardMode>,
    dismiss: Option<Vec<DismissTrigger>>,
    monitors: Option<Vec<String>>,
    #[serde(default)]
    options: Table,
    #[serde(default)]
    modules: BTreeMap<String, Table>,
    #[serde(default)]
    popup: Table,
    #[serde(default)]
    animation: Table,
    #[serde(default)]
    rule: Vec<RuleDto>,
}

impl BarConfigDto {
    /// The keys this table sets that nothing reads yet; `module`, `size` and the surface keys
    /// (`edge`, `length`, `align`, `layer`, `order`, `exclusive`) are read already.
    pub(super) fn keys_without_effect(&self) -> Vec<&'static str> {
        [
            ("visible", self.visible.is_some()),
            ("keyboard", self.keyboard.is_some()),
            ("dismiss", self.dismiss.is_some()),
            ("monitors", self.monitors.is_some()),
            ("modules", !self.modules.is_empty()),
            ("animation", !self.animation.is_empty()),
        ]
        .into_iter()
        .filter_map(|(key, set)| set.then_some(key))
        .collect()
    }

    /// The bar called `name` this table describes.
    ///
    /// # Errors
    ///
    /// Every rule the table breaks, not only the first.
    pub(super) fn into_domain(mut self, name: &str) -> Result<BarConfig, Vec<BarConfigError>> {
        let mut errors = Vec::new();
        let size = size_of(self.size.as_ref(), name, &mut errors);
        let length = length_of(self.length.as_ref(), name, &mut errors);
        let monitors = monitors_of(self.monitors.clone(), name, &mut errors);
        let rules = rules_of(std::mem::take(&mut self.rule), name, &mut errors);
        let popup = popup_of(std::mem::take(&mut self.popup), name, &mut errors);
        let valid_name = BarName::new(name)
            .inspect_err(|error| errors.push(error.clone().into()))
            .ok();
        let Some(valid_name) = valid_name else {
            return Err(errors);
        };
        let bar = BarConfig::named(valid_name)
            .with_size(size)
            .with_length(length)
            .with_monitors(monitors)
            .with_popup(popup);
        let bar = self.placement(bar);
        let bar = self.content(bar).with_rules(rules);
        errors.extend(bar.validate());
        errors.extend(bar.validate_rules());
        if errors.is_empty() {
            Ok(bar)
        } else {
            Err(errors)
        }
    }
}

impl BarConfigDto {
    /// `bar` with the keys that say where and how it sits and takes input.
    fn placement(&self, bar: BarConfig) -> BarConfig {
        let bar = bar
            .with_edge(self.edge.unwrap_or_default())
            .with_align(self.align.unwrap_or_default())
            .with_layer(self.layer.unwrap_or_default())
            .with_order(self.order.unwrap_or_default())
            .with_keyboard(self.keyboard.unwrap_or_default())
            .with_dismiss(self.dismiss.clone().unwrap_or_default());
        bar.with_exclusive(match self.exclusive {
            Some(false) => Exclusivity::Free,
            _ => Exclusivity::Reserved,
        })
        .with_visible(match self.visible {
            Some(false) => Visibility::Hidden,
            _ => Visibility::Shown,
        })
    }

    /// `bar` with the module it hosts and the options and tables that configure it.
    fn content(self, bar: BarConfig) -> BarConfig {
        let modules = self
            .modules
            .into_iter()
            .map(|(module, table)| (module, json_map_to_options(table)))
            .collect();
        let bar = bar
            .with_options(json_map_to_options(self.options))
            .with_modules(modules)
            .with_animation(json_map_to_options(self.animation))
            .with_margin(self.margin.unwrap_or_default().into_domain());
        match self.module {
            Some(module) => bar.with_module(ModuleName::new(module)),
            None => bar,
        }
    }
}

/// The thickness `size` asks for, recording what is wrong with it.
pub(super) fn size_of(
    size: Option<&SizeDto>,
    bar: &str,
    errors: &mut Vec<BarConfigError>,
) -> BarSize {
    let bar = bar.to_string();
    match size {
        None => BarSize::default(),
        Some(SizeDto::Text(text)) if text == "auto" => BarSize::Auto,
        Some(SizeDto::Number(pixels)) => match u32::try_from(*pixels) {
            Ok(pixels) if pixels >= 1 => BarSize::Pixels(pixels),
            _ => {
                errors.push(BarConfigError::BelowOnePixel { bar, key: "size" });
                BarSize::default()
            }
        },
        Some(other) => {
            let value = other.written();
            errors.push(BarConfigError::InvalidSize { bar, value });
            BarSize::default()
        }
    }
}

/// The extent `length` asks for, recording what is wrong with it.
pub(super) fn length_of(
    length: Option<&SizeDto>,
    bar: &str,
    errors: &mut Vec<BarConfigError>,
) -> BarLength {
    let bar = bar.to_string();
    match length {
        None => BarLength::Fill,
        Some(SizeDto::Text(text)) if text == "fill" => BarLength::Fill,
        Some(SizeDto::Number(pixels)) => match u32::try_from(*pixels) {
            Ok(pixels) if pixels >= 1 => BarLength::Pixels(pixels),
            _ => {
                errors.push(BarConfigError::BelowOnePixel { bar, key: "length" });
                BarLength::Fill
            }
        },
        Some(SizeDto::Text(text)) => percent_of(text, bar, errors),
    }
}

/// The percentage in `text` (`"60%"`), recording that it is malformed or outside 1 to 100.
fn percent_of(text: &str, bar: String, errors: &mut Vec<BarConfigError>) -> BarLength {
    let parsed = text
        .strip_suffix('%')
        .and_then(|digits| digits.trim().parse::<f32>().ok());
    match parsed {
        Some(percent) if (1.0..=100.0).contains(&percent) => BarLength::Percent(percent),
        Some(percent) if percent.is_finite() => {
            errors.push(BarConfigError::PercentOutOfRange { bar, percent });
            BarLength::Fill
        }
        _ => {
            let value = format!("\"{text}\"");
            errors.push(BarConfigError::InvalidLength { bar, value });
            BarLength::Fill
        }
    }
}

/// The overrides `table` sets, recording `behavior` and any key or value that is not allowed.
pub(super) fn popup_of(table: Table, bar: &str, errors: &mut Vec<BarConfigError>) -> PopupOverride {
    let bar = bar.to_string();
    if table.contains_key("behavior") {
        errors.push(BarConfigError::PopupBehaviorOverridden { bar });
        return PopupOverride::default();
    }
    let value = serde_json::Value::Object(table.into_iter().collect());
    match serde_json::from_value::<PopupOverrideDto>(value) {
        Ok(parsed) => parsed.into_domain(),
        Err(error) => {
            let reason = error.to_string();
            errors.push(BarConfigError::InvalidPopup { bar, reason });
            PopupOverride::default()
        }
    }
}

/// The output patterns of `monitors`, recording an empty list.
pub(super) fn monitors_of(
    monitors: Option<Vec<String>>,
    bar: &str,
    errors: &mut Vec<BarConfigError>,
) -> Option<MonitorPatterns> {
    let patterns = monitors?;
    let wrapped = MonitorPatterns::new(patterns);
    if wrapped.is_none() {
        errors.push(BarConfigError::EmptyMonitors {
            bar: bar.to_string(),
        });
    }
    wrapped
}
