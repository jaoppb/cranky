//! Serde shape of one `[[bar.<name>.rule]]` entry, closed to the keys a rule may hold, and its
//! conversion into the domain `BarRule`.
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::domain::{
    BarAlign, BarConfigError, BarLayer, BarOverrides, BarRule, DismissTrigger, Edge, Exclusivity,
    KeyboardMode,
};
use cranky_primitives::MonitorFocus;

use super::bar::{SizeDto, Table, length_of, monitors_of, popup_of, size_of};
use super::margin::PartialMarginConfigDto;
use super::root::json_map_to_options;

/// The `[[bar.<name>.rule]]` entry. A key that is not per monitor is read only to be refused with
/// its reason, and any other unknown key is an error.
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RuleDto {
    monitors: Option<Vec<String>>,
    focused: Option<bool>,
    edge: Option<Edge>,
    size: Option<SizeDto>,
    length: Option<SizeDto>,
    align: Option<BarAlign>,
    margin: Option<PartialMarginConfigDto>,
    layer: Option<BarLayer>,
    order: Option<i32>,
    exclusive: Option<bool>,
    keyboard: Option<KeyboardMode>,
    dismiss: Option<Vec<DismissTrigger>>,
    #[serde(default)]
    popup: Table,
    #[serde(default)]
    animation: Table,
    visible: Option<IgnoredAny>,
    module: Option<IgnoredAny>,
    options: Option<IgnoredAny>,
    modules: Option<IgnoredAny>,
}

/// Why `visible` has no place in a rule.
const VISIBLE_REASON: &str =
    "it has runtime state behind it, which a rule re-applied on every focus change would fight";

/// Why `module`, `options` and `modules` have no place in a rule.
const CONTENT_REASON: &str = "one module instance serves every output of the bar, so there is nothing per monitor to apply it to; use a second bar with its own monitors";

/// Where a rule is: the bar it belongs to and its place in the file, from 1.
struct Place<'a> {
    bar: &'a str,
    index: usize,
}

/// The rules of a bar, each converted, every error of every rule collected.
pub(super) fn rules_of(
    rules: Vec<RuleDto>,
    bar: &str,
    errors: &mut Vec<BarConfigError>,
) -> Vec<BarRule> {
    rules
        .into_iter()
        .enumerate()
        .filter_map(|(index, rule)| {
            let place = Place {
                bar,
                index: index.saturating_add(1),
            };
            rule.into_domain(&place, errors)
        })
        .collect()
}

impl RuleDto {
    /// The rule this entry describes, `None` after recording what is wrong with it.
    fn into_domain(self, place: &Place<'_>, errors: &mut Vec<BarConfigError>) -> Option<BarRule> {
        let before = errors.len();
        self.refused_keys(place, errors);
        let monitors = monitors_of(self.monitors.clone(), place.bar, errors);
        let focused = self.focused.map(MonitorFocus::from);
        if self.monitors.is_none() && focused.is_none() {
            errors.push(BarConfigError::RuleWithoutCondition {
                bar: place.bar.to_string(),
                index: place.index,
            });
        }
        let overrides = self.overrides(place.bar, errors);
        if errors.len() > before {
            return None;
        }
        BarRule::new(monitors, focused, overrides)
    }

    /// Records each key of this entry that no rule may set.
    fn refused_keys(&self, place: &Place<'_>, errors: &mut Vec<BarConfigError>) {
        let refused = [
            ("visible", self.visible.is_some(), VISIBLE_REASON),
            ("module", self.module.is_some(), CONTENT_REASON),
            ("options", self.options.is_some(), CONTENT_REASON),
            ("modules", self.modules.is_some(), CONTENT_REASON),
        ];
        errors.extend(
            refused
                .into_iter()
                .filter(|(_, set, _)| *set)
                .map(|(key, _, reason)| BarConfigError::RuleKeyNotOverridable {
                    bar: place.bar.to_string(),
                    index: place.index,
                    key,
                    reason,
                }),
        );
    }

    /// The keys this entry overrides.
    fn overrides(self, bar: &str, errors: &mut Vec<BarConfigError>) -> BarOverrides {
        let size = self
            .size
            .as_ref()
            .map(|size| size_of(Some(size), bar, errors));
        let length = self
            .length
            .as_ref()
            .map(|length| length_of(Some(length), bar, errors));
        let overrides = BarOverrides::default()
            .with_popup(popup_of(self.popup, bar, errors))
            .with_animation(json_map_to_options(self.animation));
        let overrides = set(overrides, self.edge, BarOverrides::with_edge);
        let overrides = set(overrides, size, BarOverrides::with_size);
        let overrides = set(overrides, length, BarOverrides::with_length);
        let overrides = set(overrides, self.align, BarOverrides::with_align);
        let overrides = set(overrides, self.layer, BarOverrides::with_layer);
        let overrides = set(overrides, self.order, BarOverrides::with_order);
        let exclusive = self.exclusive.map(Exclusivity::from);
        let overrides = set(overrides, exclusive, BarOverrides::with_exclusive);
        let overrides = set(overrides, self.keyboard, BarOverrides::with_keyboard);
        let overrides = set(overrides, self.dismiss, BarOverrides::with_dismiss);
        let margin = self.margin.map(PartialMarginConfigDto::into_domain);
        set(overrides, margin, BarOverrides::with_margin)
    }
}

/// `overrides` with `value` set through `setter` when there is one.
fn set<T>(
    overrides: BarOverrides,
    value: Option<T>,
    setter: fn(BarOverrides, T) -> BarOverrides,
) -> BarOverrides {
    match value {
        Some(value) => setter(overrides, value),
        None => overrides,
    }
}
