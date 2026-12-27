//! Serde shape of one `[surface.<name>]` table, or `[bar.<name>]`, closed to the keys of a
//! surface, and its conversion into the domain `BarConfig`, which checks every value before it
//! is built.
use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use crate::domain::{
    Anchor, BarAlign, BarConfig, BarConfigError, BarLayer, BarLength, BarName, BarSize,
    DismissTrigger, Edge, Exclusivity, Extent, Extents, InputMode, KeyboardMode, MonitorPatterns,
    Placement, PopupOverride, Visibility,
};
use cranky_primitives::ModuleName;

use super::margin::MarginConfigDto;
use super::root::json_map_to_options;
use super::rule::{RuleDto, rules_of};
use super::spelling::Spelling;
use super::style::{PaintDto, PopupOverrideDto};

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

/// The `[surface.<name>]` or `[bar.<name>]` table. An unknown key is an error, so a typo is
/// caught and a later key can never take over a module option: those live in `options`.
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct BarConfigDto {
    module: Option<String>,
    edge: Option<Edge>,
    size: Option<SizeDto>,
    length: Option<SizeDto>,
    align: Option<BarAlign>,
    anchor: Option<Anchor>,
    width: Option<SizeDto>,
    height: Option<SizeDto>,
    margin: Option<MarginConfigDto>,
    layer: Option<BarLayer>,
    order: Option<i32>,
    exclusive: Option<bool>,
    paint: Option<PaintDto>,
    visible: Option<bool>,
    keyboard: Option<KeyboardMode>,
    input: Option<InputMode>,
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
    /// The surface called `name` this table, written as `spelling`, describes.
    ///
    /// # Errors
    ///
    /// Every rule the table breaks, not only the first.
    pub(super) fn into_domain(
        mut self,
        name: &str,
        spelling: Spelling,
    ) -> Result<BarConfig, Vec<BarConfigError>> {
        let mut errors = Vec::new();
        let label = spelling.label(name);
        self.refuse_foreign_keys((spelling, &label), &mut errors);
        let placement = self.placement_of((spelling, &label), &mut errors);
        let monitors = monitors_of(self.monitors.clone(), &label, &mut errors);
        let rules = std::mem::take(&mut self.rule);
        let rules = rules_of(rules, (spelling, &label), &mut errors);
        let popup = popup_of(self.popup_table(spelling), &label, &mut errors);
        let Some(valid_name) = valid_name(name, spelling, &mut errors) else {
            return Err(errors);
        };
        let bar = BarConfig::named(valid_name)
            .with_placement(placement)
            .with_monitors(monitors);
        let bar = self.input(bar, spelling);
        let bar = self.content(bar).with_rules(rules).with_popup(popup);
        errors.extend(bar.validate_as(&label));
        errors.extend(bar.validate_rules_as(&label));
        if errors.is_empty() {
            Ok(bar)
        } else {
            Err(errors)
        }
    }
}

/// `name` as the name of a surface, recording why it cannot be one.
fn valid_name(name: &str, spelling: Spelling, errors: &mut Vec<BarConfigError>) -> Option<BarName> {
    BarName::new(name)
        .inspect_err(|error| {
            errors.push(match spelling {
                Spelling::Bar => error.clone().into(),
                Spelling::Surface => BarConfigError::InvalidSurfaceName {
                    name: name.to_string(),
                },
            });
        })
        .ok()
}

impl BarConfigDto {
    /// Records each placement key of the other spelling.
    fn refuse_foreign_keys(
        &self,
        (spelling, label): (Spelling, &str),
        errors: &mut Vec<BarConfigError>,
    ) {
        let keys = [
            ("size", Spelling::Bar, self.size.is_some()),
            ("length", Spelling::Bar, self.length.is_some()),
            ("align", Spelling::Bar, self.align.is_some()),
            ("anchor", Spelling::Surface, self.anchor.is_some()),
            ("width", Spelling::Surface, self.width.is_some()),
            ("height", Spelling::Surface, self.height.is_some()),
            ("input", Spelling::Surface, self.input.is_some()),
        ];
        spelling.refuse_foreign((label, keys), errors);
    }

    /// Where the table puts the surface, recording what is wrong with its sizes.
    fn placement_of(
        &self,
        (spelling, label): (Spelling, &str),
        errors: &mut Vec<BarConfigError>,
    ) -> Placement {
        match spelling {
            Spelling::Bar => {
                let size = size_of(self.size.as_ref(), label, errors);
                let length = length_of(self.length.as_ref(), label, errors);
                let edge = self.edge.unwrap_or_default();
                Placement::of_bar(edge, (size, length), self.align.unwrap_or_default())
            }
            Spelling::Surface => self.surface_placement(label, errors),
        }
    }

    /// The `anchor`, `width`, `height` and `edge` of a surface: a filled 30 pixel strip along
    /// its anchor's edge, the top one by default.
    fn surface_placement(&self, label: &str, errors: &mut Vec<BarConfigError>) -> Placement {
        let anchor = self.anchor.unwrap_or_default();
        let thickness = Extent::from(BarSize::default());
        let (width, height) = match anchor {
            Anchor::Left | Anchor::Right => (thickness, Extent::Fill),
            _ => (Extent::Fill, thickness),
        };
        let extents = Extents::new(
            extent_of(self.width.as_ref(), ("width", label), errors).unwrap_or(width),
            extent_of(self.height.as_ref(), ("height", label), errors).unwrap_or(height),
        );
        Placement::new(anchor, extents).with_corner_edge(self.edge)
    }

    /// The popup table, without the removed `embed` of a bar's, which the loader refuses with an
    /// error of its own.
    fn popup_table(&mut self, spelling: Spelling) -> Table {
        let mut table = std::mem::take(&mut self.popup);
        if spelling == Spelling::Bar {
            table.remove("embed");
        }
        table
    }

    /// `bar` with the keys that say how it is stacked, shown and takes input.
    fn input(&self, bar: BarConfig, spelling: Spelling) -> BarConfig {
        let bar = bar
            .with_layer(self.layer.unwrap_or_default())
            .with_order(self.order.unwrap_or_default())
            .with_keyboard(self.keyboard.unwrap_or_default())
            .with_input(self.input.unwrap_or_default())
            .with_dismiss(self.dismiss.clone().unwrap_or_default())
            .with_paint(self.paint.unwrap_or_default().into_domain());
        bar.with_exclusive(
            self.exclusive
                .map_or_else(|| spelling.default_exclusivity(), Exclusivity::from),
        )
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
            errors.push(BarConfigError::PercentOutOfRange {
                bar,
                key: "length",
                percent,
            });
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

/// The extent a surface's `width` or `height` asks for, `None` when unset, recording what is
/// wrong with it.
pub(super) fn extent_of(
    written: Option<&SizeDto>,
    (key, label): (&'static str, &str),
    errors: &mut Vec<BarConfigError>,
) -> Option<Extent> {
    let written = written?;
    let extent = match written {
        SizeDto::Text(text) if text == "fill" => Ok(Extent::Fill),
        SizeDto::Text(text) if text == "auto" => Ok(Extent::Auto),
        SizeDto::Number(pixels) => pixels_of(*pixels, (key, label)),
        SizeDto::Text(text) => share_of(text, (key, label)),
    };
    extent.map_err(|error| errors.push(error)).ok()
}

/// A whole number of pixels, at least 1.
fn pixels_of(pixels: i64, (key, label): (&'static str, &str)) -> Result<Extent, BarConfigError> {
    u32::try_from(pixels)
        .ok()
        .filter(|pixels| *pixels >= 1)
        .map(Extent::Pixels)
        .ok_or_else(|| BarConfigError::BelowOnePixel {
            bar: label.to_string(),
            key,
        })
}

/// The percentage in `text` (`"60%"`), from 1 to 100.
fn share_of(text: &str, (key, label): (&'static str, &str)) -> Result<Extent, BarConfigError> {
    let bar = label.to_string();
    let parsed = text
        .strip_suffix('%')
        .and_then(|digits| digits.trim().parse::<f32>().ok())
        .filter(|percent| percent.is_finite());
    match parsed {
        Some(percent) if (1.0..=100.0).contains(&percent) => Ok(Extent::Percent(percent)),
        Some(percent) => Err(BarConfigError::PercentOutOfRange { bar, key, percent }),
        None => {
            let value = format!("\"{text}\"");
            Err(BarConfigError::InvalidExtent { bar, key, value })
        }
    }
}
