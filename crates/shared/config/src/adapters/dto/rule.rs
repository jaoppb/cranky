//! Serde shape of one `[[bar.<name>.rule]]` entry, closed to the keys a rule may hold, and its
//! conversion into the domain `BarRule`.
use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::domain::{
    Anchor, BarAlign, BarConfigError, BarLayer, BarOverrides, BarRule, DismissTrigger, Edge,
    Exclusivity, InputMode, KeyboardMode,
};
use cranky_primitives::{ModuleOptions, MonitorFocus};

use super::bar::{SizeDto, Table, extent_of, length_of, monitors_of, popup_of, size_of};
use super::margin::PartialMarginConfigDto;
use super::root::json_map_to_options;
use super::spelling::Spelling;
use super::style::PaintDto;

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
    anchor: Option<Anchor>,
    width: Option<SizeDto>,
    height: Option<SizeDto>,
    margin: Option<PartialMarginConfigDto>,
    layer: Option<BarLayer>,
    order: Option<i32>,
    exclusive: Option<bool>,
    paint: Option<PaintDto>,
    keyboard: Option<KeyboardMode>,
    input: Option<InputMode>,
    dismiss: Option<Vec<DismissTrigger>>,
    #[serde(default)]
    popup: Table,
    #[serde(default)]
    animation: Table,
    options: Option<Table>,
    modules: Option<BTreeMap<String, Table>>,
    visible: Option<IgnoredAny>,
    module: Option<IgnoredAny>,
}

/// Why `visible` has no place in a rule.
const VISIBLE_REASON: &str =
    "it has runtime state behind it, which a rule re-applied on every focus change would fight";

/// Why `module` has no place in a rule.
const MODULE_REASON: &str =
    "a different root module is a different bar; use a second bar with its own monitors";

/// Why `options` and `modules` have no place in a rule that states `focused`.
const FOCUS_CONTENT_REASON: &str = "content that followed focus would respawn the bar's scripts on every focus move; state only monitors, or use a second bar";

/// Why `paint` has no place in a rule that states `focused`.
const FOCUS_PAINT_REASON: &str =
    "the bar's surfaces would be rebuilt on every focus move; state only monitors";

/// Where a rule is: the bar it belongs to and its place in the file, from 1.
struct Place<'a> {
    bar: &'a str,
    spelling: Spelling,
    index: usize,
}

/// The rules of a bar, each converted, every error of every rule collected.
pub(super) fn rules_of(
    rules: Vec<RuleDto>,
    (spelling, bar): (Spelling, &str),
    errors: &mut Vec<BarConfigError>,
) -> Vec<BarRule> {
    rules
        .into_iter()
        .enumerate()
        .filter_map(|(index, rule)| {
            let place = Place {
                bar,
                spelling,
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
        self.foreign_keys(place, errors);
        let monitors = monitors_of(self.monitors.clone(), place.bar, errors);
        let focused = self.focused.map(MonitorFocus::from);
        if self.monitors.is_none() && focused.is_none() {
            errors.push(BarConfigError::RuleWithoutCondition {
                bar: place.bar.to_string(),
                index: place.index,
            });
        }
        let overrides = self.overrides((place.spelling, place.bar), errors);
        if errors.len() > before {
            return None;
        }
        BarRule::new(monitors, focused, overrides)
    }

    /// Records each key of this entry that no rule may set.
    fn refused_keys(&self, place: &Place<'_>, errors: &mut Vec<BarConfigError>) {
        let focused = self.focused.is_some();
        let content = focused.then_some(FOCUS_CONTENT_REASON);
        let refused = [
            ("visible", self.visible.is_some(), Some(VISIBLE_REASON)),
            ("module", self.module.is_some(), Some(MODULE_REASON)),
            ("options", self.options.is_some(), content),
            ("modules", self.modules.is_some(), content),
            (
                "paint",
                self.paint.is_some(),
                focused.then_some(FOCUS_PAINT_REASON),
            ),
        ];
        errors.extend(refused.into_iter().filter_map(|(key, set, reason)| {
            let reason = reason.filter(|_| set)?;
            Some(BarConfigError::RuleKeyNotOverridable {
                bar: place.bar.to_string(),
                index: place.index,
                key,
                reason,
            })
        }));
    }

    /// Records each placement key of the other spelling.
    fn foreign_keys(&self, place: &Place<'_>, errors: &mut Vec<BarConfigError>) {
        let keys = [
            ("size", Spelling::Bar, self.size.is_some()),
            ("length", Spelling::Bar, self.length.is_some()),
            ("align", Spelling::Bar, self.align.is_some()),
            ("anchor", Spelling::Surface, self.anchor.is_some()),
            ("width", Spelling::Surface, self.width.is_some()),
            ("height", Spelling::Surface, self.height.is_some()),
            ("input", Spelling::Surface, self.input.is_some()),
        ];
        place.spelling.refuse_foreign((place.bar, keys), errors);
    }

    /// The keys this entry overrides.
    fn overrides(
        mut self,
        (spelling, bar): (Spelling, &str),
        errors: &mut Vec<BarConfigError>,
    ) -> BarOverrides {
        let overrides = BarOverrides::default()
            .with_popup(popup_of(std::mem::take(&mut self.popup), bar, errors))
            .with_animation(json_map_to_options(std::mem::take(&mut self.animation)))
            .with_options(json_map_to_options(self.options.take().unwrap_or_default()))
            .with_modules(modules_of(self.modules.take().unwrap_or_default()));
        let overrides = match spelling {
            Spelling::Bar => self.bar_placement(overrides, (bar, errors)),
            Spelling::Surface => self.surface_placement(overrides, (bar, errors)),
        };
        self.surface_overrides(overrides)
    }

    /// `overrides` with the `edge`, `size`, `length` and `align` of a bar's rule.
    fn bar_placement(
        &self,
        overrides: BarOverrides,
        (bar, errors): (&str, &mut Vec<BarConfigError>),
    ) -> BarOverrides {
        let size = self
            .size
            .as_ref()
            .map(|size| size_of(Some(size), bar, errors));
        let length = self
            .length
            .as_ref()
            .map(|length| length_of(Some(length), bar, errors));
        let overrides = set(overrides, self.edge, BarOverrides::with_edge);
        let overrides = set(overrides, size, BarOverrides::with_size);
        let overrides = set(overrides, length, BarOverrides::with_length);
        set(overrides, self.align, BarOverrides::with_align)
    }

    /// `overrides` with the `anchor`, `width`, `height` and `edge` of a surface's rule.
    fn surface_placement(
        &self,
        overrides: BarOverrides,
        (bar, errors): (&str, &mut Vec<BarConfigError>),
    ) -> BarOverrides {
        let width = extent_of(self.width.as_ref(), ("width", bar), errors);
        let height = extent_of(self.height.as_ref(), ("height", bar), errors);
        let overrides = set(overrides, self.anchor, BarOverrides::with_anchor);
        let overrides = set(overrides, width, BarOverrides::with_width);
        let overrides = set(overrides, height, BarOverrides::with_height);
        set(overrides, self.edge, BarOverrides::with_corner_edge)
    }

    /// `overrides` with the scalar keys of the surface and of the input this entry sets.
    fn surface_overrides(&mut self, overrides: BarOverrides) -> BarOverrides {
        let overrides = set(overrides, self.layer, BarOverrides::with_layer);
        let overrides = set(overrides, self.order, BarOverrides::with_order);
        let exclusive = self.exclusive.map(Exclusivity::from);
        let overrides = set(overrides, exclusive, BarOverrides::with_exclusive);
        let paint = self.paint.map(PaintDto::into_domain);
        let overrides = set(overrides, paint, BarOverrides::with_paint);
        let overrides = set(overrides, self.keyboard, BarOverrides::with_keyboard);
        let overrides = set(overrides, self.input, BarOverrides::with_input);
        let overrides = set(overrides, self.dismiss.take(), BarOverrides::with_dismiss);
        let margin = self.margin.take().map(PartialMarginConfigDto::into_domain);
        set(overrides, margin, BarOverrides::with_margin)
    }
}

/// The options of each module of `modules`.
fn modules_of(modules: BTreeMap<String, Table>) -> BTreeMap<String, ModuleOptions> {
    modules
        .into_iter()
        .map(|(module, table)| (module, json_map_to_options(table)))
        .collect()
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
