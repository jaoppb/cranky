//! The per-rule declared style the cascade merges, and the resolution of its inheritance,
//! `font-size` and custom properties for one element.

use super::super::computed_style::ComputedStyle;
use super::declared_length::DeclaredLength;
use super::declared_lengths::DeclaredLengths;
use super::declared_lengths_apply::FontSizeBases;
use super::declared_parts::{Cascade, CssWideKeyword};
use super::declared_parts::{DeclaredValues, FontRelativeLengths, VarDeclarations};
use super::inherited::{DEFAULT_FONT_SIZE, InheritedStyle};
use super::var_substitution::substitute_vars;
use crate::styling::ports::PropertyReparser;
use cranky_config::domain::{FontFamily, FontSize};
use cranky_primitives::TextAlign;
use cranky_primitives::color::DrawingColor;
use std::collections::HashMap;
use std::sync::Arc;

/// The five properties this renderer treats as naturally inherited, each
/// possibly carrying an explicit CSS-wide keyword instead of a normal
/// value.
///
/// Produced by the adapter from a rule's raw declarations — `inherit`/
/// `initial` only exist as syntax at that layer — and consumed by
/// `DeclaredStyle::from_parts`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct InheritableKeywords {
    pub(crate) color: Option<CssWideKeyword>,
    pub(crate) accent_color: Option<CssWideKeyword>,
    pub(crate) font_family: Option<CssWideKeyword>,
    pub(crate) font_size: Option<CssWideKeyword>,
    pub(crate) text_align: Option<CssWideKeyword>,
}

/// One rule's declarations before inheritance, `em`/`rem`, and `var()` are
/// resolved.
///
/// Every property except the five inheritable ones and the twenty
/// length-bearing ones (see `DeclaredLengths`) collapses straight to
/// `ComputedStyle`'s `Option<T>` shape exactly as before (`rest`) — nothing
/// else in this codebase's grammar ever inherits, gets explicitly reset, or
/// carries a font-relative unit. `custom_properties`/`pending_vars` are
/// this rule's `--name: ...` declarations and its uses of `var(...)`,
/// respectively — both need the element's resolved inheritance chain
/// before they mean anything, so neither can collapse into `rest` at parse
/// time either.
#[derive(Debug, Clone, Default)]
pub(crate) struct DeclaredStyle {
    rest: ComputedStyle,
    color: Cascade<DrawingColor>,
    accent_color: Cascade<DrawingColor>,
    font_family: Cascade<Arc<str>>,
    font_size: Cascade<DeclaredLength>,
    text_align: Cascade<TextAlign>,
    lengths: DeclaredLengths,
    custom_properties: HashMap<String, String>,
    pending_vars: HashMap<String, String>,
}

impl DeclaredStyle {
    /// Builds a `DeclaredStyle` from one rule's already-parsed
    /// `ComputedStyle` with any CSS-wide keywords the adapter found on the
    /// inheritable properties (`values`), `font-size`'s own declaration if it
    /// used a font-relative unit with every other length property's
    /// declaration that did (`relative`), and this rule's own `--name`
    /// declarations with any of its properties whose value referenced
    /// `var(...)` (`vars`).
    #[must_use]
    pub(crate) fn from_parts(
        values: DeclaredValues,
        relative: FontRelativeLengths,
        vars: VarDeclarations,
    ) -> Self {
        let (computed, keywords) = values.into_parts();
        let (font_size_declared, lengths) = relative.into_parts();
        let (custom_properties, pending_vars) = vars.into_parts();
        let font_family = computed
            .font_family()
            .map(|family| Arc::from(family.as_str()));
        Self {
            color: cascade_from(keywords.color, computed.color().cloned()),
            accent_color: cascade_from(keywords.accent_color, computed.accent_color().cloned()),
            font_family: cascade_from(keywords.font_family, font_family),
            font_size: font_size_cascade(keywords.font_size, font_size_declared, &computed),
            text_align: cascade_from(keywords.text_align, computed.text_align()),
            rest: computed,
            lengths,
            custom_properties,
            pending_vars,
        }
    }

    /// Overlays a later rule's declarations on this one: each property `other` declared, by
    /// value or CSS-wide keyword, replaces this one, and its custom properties and `var()` uses
    /// are added over these.
    pub(crate) fn merge_with(&mut self, other: &Self) {
        self.rest.merge_with(&other.rest);
        self.color.override_with(&other.color);
        self.accent_color.override_with(&other.accent_color);
        self.font_family.override_with(&other.font_family);
        self.font_size.override_with(&other.font_size);
        self.text_align.override_with(&other.text_align);
        self.lengths.merge_with(&other.lengths);
        self.custom_properties
            .extend(other.custom_properties.clone());
        self.pending_vars.extend(other.pending_vars.clone());
    }

    /// Resolves inheritance, `em`/`rem`, and `var()`: a property left
    /// `NotDeclared` (or explicitly `inherit`) takes the parent's value;
    /// `initial` resets it regardless of what the parent had; a declared
    /// `Value` always wins. Font-size resolves first, since every other
    /// length's `em` is relative to *this* element's own font-size, not
    /// its parent's. `var()` substitution — needing this element's fully
    /// resolved custom properties — resolves last, via `reparser` (a
    /// `var()`-resolved length still assumes a fixed font-size base, since
    /// re-running `DeclaredLengths` resolution against a second, later
    /// value is out of scope here).
    #[must_use]
    pub(crate) fn collapse(
        mut self,
        inherited: &InheritedStyle,
        reparser: &dyn PropertyReparser,
    ) -> (ComputedStyle, InheritedStyle) {
        let mut computed = std::mem::take(&mut self.rest);
        self.resolve_inheritable(&mut computed, inherited);
        self.resolve_font_relative(&mut computed, inherited);
        let own_custom = own_custom_properties(self.custom_properties, inherited);
        // Name order, not hash order: properties that set the same field (`border` and
        // `border-image-source` both set the border colour) must land the same way every time.
        let mut pending: Vec<_> = self.pending_vars.iter().collect();
        pending.sort_unstable_by_key(|(name, _)| name.as_str());
        for (name, raw_value) in pending {
            let substituted = substitute_vars(raw_value, &own_custom);
            let reparsed = reparser.reparse(name, &substituted);
            computed.merge_with(&reparsed);
        }
        let next_inherited = inherited.descend(&computed, own_custom);
        (computed, next_inherited)
    }

    /// Sets color, accent color, font family and text alignment on `computed`, in that order,
    /// each from this rule's cascade (moved out, as `collapse` consumes the style) or else the
    /// parent's value; one that resolves to nothing leaves `computed`'s own value alone.
    fn resolve_inheritable(&mut self, computed: &mut ComputedStyle, inherited: &InheritedStyle) {
        if let Some(color) = resolve(std::mem::take(&mut self.color), inherited.color()) {
            computed.set_color(color);
        }
        if let Some(accent) = resolve(
            std::mem::take(&mut self.accent_color),
            inherited.accent_color(),
        ) {
            computed.set_accent_color(accent);
        }
        if let Some(family) = resolve(
            std::mem::take(&mut self.font_family),
            inherited.font_family(),
        ) {
            computed.set_font_family(FontFamily::new(family.to_string()));
        }
        if let Some(align) = resolve(self.text_align, inherited.text_align().as_ref()) {
            computed.set_text_align(align);
        }
    }

    /// Resolves this element's own font-size onto `computed`, then every other length against
    /// it: the `em` base is that font-size when resolved, else the same fallback the renderer
    /// uses when painting an element with no font-size anywhere in its ancestry.
    fn resolve_font_relative(&self, computed: &mut ComputedStyle, inherited: &InheritedStyle) {
        let own_font_size = resolve_font_size(self.font_size, inherited);
        if let Some(size) = own_font_size {
            computed.set_font_size(size);
        }
        let em_base = own_font_size.unwrap_or(FontSize::new(DEFAULT_FONT_SIZE));
        self.lengths.apply(
            computed,
            FontSizeBases::new(em_base, inherited.root_font_size()),
        );
    }
}

/// Small resolution helpers `DeclaredStyle::collapse` uses.
fn cascade_from<T>(keyword: Option<CssWideKeyword>, value: Option<T>) -> Cascade<T> {
    match keyword {
        Some(CssWideKeyword::Inherit) => Cascade::Inherit,
        Some(CssWideKeyword::Initial) => Cascade::Initial,
        None => value.map_or(Cascade::NotDeclared, Cascade::Value),
    }
}

fn resolve<T: Clone>(cascade: Cascade<T>, inherited: Option<&T>) -> Option<T> {
    match cascade {
        Cascade::Value(value) => Some(value),
        Cascade::NotDeclared | Cascade::Inherit => inherited.cloned(),
        Cascade::Initial => None,
    }
}

/// `font-size`'s cascade for one rule, unless a CSS-wide keyword overrides it.
///
/// The ordinary (non-relative) property pipeline already resolved font-size into `computed` —
/// assuming a fixed base if it happened to be em/rem. The font-relative declaration (`relative`)
/// overrides that assumption with the real declaration whenever one was found.
fn font_size_cascade(
    keyword: Option<CssWideKeyword>,
    relative: Option<DeclaredLength>,
    computed: &ComputedStyle,
) -> Cascade<DeclaredLength> {
    let declared = relative.or_else(|| {
        computed
            .font_size()
            .map(|font_size| DeclaredLength::Pixels(font_size.value()))
    });
    cascade_from(keyword, declared)
}

/// `font-size` gets its own resolution instead of the generic `resolve`
/// above.
///
/// Even a *declared* `em`/`rem` value still needs arithmetic against the
/// parent's font-size and the root base, which `resolve`'s plain
/// pass-through doesn't do.
fn resolve_font_size(
    cascade: Cascade<DeclaredLength>,
    inherited: &InheritedStyle,
) -> Option<FontSize> {
    match cascade {
        Cascade::Value(length) => font_size_from_length(length, inherited),
        Cascade::NotDeclared | Cascade::Inherit => inherited.font_size().copied(),
        Cascade::Initial => Some(FontSize::new(DEFAULT_FONT_SIZE)),
    }
}

/// The font-size a declared length gives: `%` and `em` scale the parent's font-size (or the
/// default when no ancestor has one), `rem` the root's, and `auto` keeps the parent's.
fn font_size_from_length(length: DeclaredLength, inherited: &InheritedStyle) -> Option<FontSize> {
    let parent = inherited
        .font_size()
        .copied()
        .unwrap_or(FontSize::new(DEFAULT_FONT_SIZE))
        .value();
    match length {
        DeclaredLength::Pixels(pixels) => Some(FontSize::new(pixels)),
        DeclaredLength::Percent(percentage) => Some(FontSize::new(percentage / 100.0 * parent)),
        DeclaredLength::Ems(ems) => Some(FontSize::new(ems * parent)),
        DeclaredLength::Rem(root_ems) => {
            Some(FontSize::new(root_ems * inherited.root_font_size().value()))
        }
        DeclaredLength::Calc {
            percent,
            px,
            ems,
            rem,
        } => {
            // font-size is the one length where a calc() percent term is
            // resolvable at style time rather than needing the layout
            // engine's second pass: both `%` and `em` are defined as
            // relative to the *parent's* font-size, which is already known
            // here.
            let px_total = (percent / 100.0 + ems).mul_add(parent, px);
            Some(FontSize::new(
                rem.mul_add(inherited.root_font_size().value(), px_total),
            ))
        }
        DeclaredLength::Auto => inherited.font_size().copied(),
    }
}

/// The custom properties this element's children resolve `var()` against: the parent's,
/// overridden by whatever this element declared (`declared`) — cheap when it declared none
/// (an `Arc` clone, no copy).
fn own_custom_properties(
    declared: HashMap<String, String>,
    inherited: &InheritedStyle,
) -> Arc<HashMap<String, String>> {
    if declared.is_empty() {
        Arc::clone(inherited.custom_properties())
    } else {
        let mut merged = (**inherited.custom_properties()).clone();
        merged.extend(declared);
        Arc::new(merged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopReparser;
    impl PropertyReparser for NoopReparser {
        fn reparse(&self, _name: &str, _value: &str) -> ComputedStyle {
            ComputedStyle::default()
        }
    }

    /// A reparser that reads only `background-color`, as a color, and ignores every other
    /// property.
    struct BackgroundReparser;
    impl PropertyReparser for BackgroundReparser {
        fn reparse(&self, name: &str, value: &str) -> ComputedStyle {
            background_only(name, value)
        }
    }

    /// The style `value` gives when `name` is `background-color`, else the default style.
    fn background_only(name: &str, value: &str) -> ComputedStyle {
        let mut style = ComputedStyle::default();
        if name == "background-color" {
            style.set_background(DrawingColor::parse(value.trim()).unwrap());
        }
        style
    }

    fn color(hex: &str) -> DrawingColor {
        DrawingColor::parse(hex).unwrap()
    }

    fn declared(computed: ComputedStyle, keywords: InheritableKeywords) -> DeclaredStyle {
        DeclaredStyle::from_parts(
            DeclaredValues::new(computed, keywords),
            FontRelativeLengths::default(),
            VarDeclarations::default(),
        )
    }

    fn collapse(style: DeclaredStyle, inherited: &InheritedStyle) -> ComputedStyle {
        style.collapse(inherited, &NoopReparser).0
    }

    #[test]
    fn test_not_declared_falls_back_to_inherited() {
        let style = declared(ComputedStyle::default(), InheritableKeywords::default());
        let mut parent = ComputedStyle::default();
        parent.set_color(color("#ffffff"));
        let inherited = InheritedStyle::default().descend(&parent, Arc::new(HashMap::new()));

        let computed = collapse(style, &inherited);
        assert_eq!(computed.color(), Some(&color("#ffffff")));
    }

    #[test]
    fn test_declared_value_wins_over_inherited() {
        let mut own = ComputedStyle::default();
        own.set_color(color("#000000"));
        let style = declared(own, InheritableKeywords::default());

        let mut parent = ComputedStyle::default();
        parent.set_color(color("#ffffff"));
        let inherited = InheritedStyle::default().descend(&parent, Arc::new(HashMap::new()));

        let computed = collapse(style, &inherited);
        assert_eq!(computed.color(), Some(&color("#000000")));
    }

    #[test]
    fn test_explicit_initial_does_not_inherit() {
        let style = declared(
            ComputedStyle::default(),
            InheritableKeywords {
                color: Some(CssWideKeyword::Initial),
                ..Default::default()
            },
        );
        let mut parent = ComputedStyle::default();
        parent.set_color(color("#ffffff"));
        let inherited = InheritedStyle::default().descend(&parent, Arc::new(HashMap::new()));

        let computed = collapse(style, &inherited);
        assert_eq!(computed.color(), None);
    }

    #[test]
    fn test_explicit_inherit_keyword_pulls_parent_value() {
        let style = declared(
            ComputedStyle::default(),
            InheritableKeywords {
                color: Some(CssWideKeyword::Inherit),
                ..Default::default()
            },
        );
        let mut parent = ComputedStyle::default();
        parent.set_color(color("#123456"));
        let inherited = InheritedStyle::default().descend(&parent, Arc::new(HashMap::new()));

        let computed = collapse(style, &inherited);
        assert_eq!(computed.color(), Some(&color("#123456")));
    }

    #[test]
    fn test_merge_with_prefers_last_declared_over_not_declared() {
        let mut base = declared(
            {
                let mut style = ComputedStyle::default();
                style.set_color(color("#000000"));
                style
            },
            InheritableKeywords::default(),
        );
        let override_style = declared(ComputedStyle::default(), InheritableKeywords::default());

        base.merge_with(&override_style);
        let computed = collapse(base, &InheritedStyle::default());
        // override_style declared nothing, so the earlier value survives.
        assert_eq!(computed.color(), Some(&color("#000000")));
    }

    #[test]
    fn test_em_font_size_resolves_against_parent() {
        let style = DeclaredStyle::from_parts(
            DeclaredValues::new(ComputedStyle::default(), InheritableKeywords::default()),
            FontRelativeLengths::new(Some(DeclaredLength::Ems(1.5)), DeclaredLengths::default()),
            VarDeclarations::default(),
        );
        let mut parent = ComputedStyle::default();
        parent.set_font_size(FontSize::new(20.0));
        let inherited = InheritedStyle::default().descend(&parent, Arc::new(HashMap::new()));

        let computed = collapse(style, &inherited);
        assert_eq!(computed.font_size().map(FontSize::value), Some(30.0));
    }

    #[test]
    fn test_rem_font_size_resolves_against_root_not_parent() {
        let style = DeclaredStyle::from_parts(
            DeclaredValues::new(ComputedStyle::default(), InheritableKeywords::default()),
            FontRelativeLengths::new(Some(DeclaredLength::Rem(2.0)), DeclaredLengths::default()),
            VarDeclarations::default(),
        );
        let mut parent = ComputedStyle::default();
        parent.set_font_size(FontSize::new(20.0));
        let inherited = InheritedStyle::default().descend(&parent, Arc::new(HashMap::new()));

        let computed = collapse(style, &inherited);
        // Root base is DEFAULT_FONT_SIZE (14.0), not the parent's 20.0.
        assert_eq!(computed.font_size().map(FontSize::value), Some(28.0));
    }

    #[test]
    fn test_em_width_resolves_against_own_font_size() {
        let mut own = ComputedStyle::default();
        own.set_font_size(FontSize::new(10.0));
        let mut lengths = DeclaredLengths::default();
        lengths.set_width(DeclaredLength::Ems(2.0));
        let style = DeclaredStyle::from_parts(
            DeclaredValues::new(own, InheritableKeywords::default()),
            FontRelativeLengths::new(None, lengths),
            VarDeclarations::default(),
        );

        let computed = collapse(style, &InheritedStyle::default());
        assert_eq!(
            computed.width(),
            Some(crate::styling::domain::CssLength::Pixels(20.0))
        );
    }

    #[test]
    fn test_custom_property_inherits_and_child_sees_it() {
        let mut custom = HashMap::new();
        custom.insert("--bg".to_string(), "#1a1b26".to_string());
        let style = DeclaredStyle::from_parts(
            DeclaredValues::new(ComputedStyle::default(), InheritableKeywords::default()),
            FontRelativeLengths::default(),
            VarDeclarations::new(custom, HashMap::new()),
        );

        let (_, next_inherited) = style.collapse(&InheritedStyle::default(), &NoopReparser);
        assert_eq!(
            next_inherited
                .custom_properties()
                .get("--bg")
                .map(String::as_str),
            Some("#1a1b26")
        );
    }

    #[test]
    fn test_pending_var_is_substituted_and_reparsed() {
        let mut custom = HashMap::new();
        custom.insert("--bg".to_string(), "#7aa2f7".to_string());
        let mut pending = HashMap::new();
        pending.insert("background-color".to_string(), "var(--bg)".to_string());

        let style = DeclaredStyle::from_parts(
            DeclaredValues::new(ComputedStyle::default(), InheritableKeywords::default()),
            FontRelativeLengths::default(),
            VarDeclarations::new(HashMap::new(), pending),
        );
        let inherited =
            InheritedStyle::default().descend(&ComputedStyle::default(), Arc::new(custom));

        let (computed, _) = style.collapse(&inherited, &BackgroundReparser);
        assert_eq!(
            computed.background(),
            Some(&DrawingColor::parse("#7aa2f7").unwrap())
        );
    }
}

#[cfg(test)]
mod declared_style_resolve_tests {
    use super::*;
    use crate::styling::domain::ComputedStyle;
    use std::collections::HashMap;
    use std::sync::Arc;

    /// What a child of an element whose computed font-size is `parent` inherits.
    fn under_parent(parent: Option<f32>) -> InheritedStyle {
        let mut style = ComputedStyle::default();
        if let Some(size) = parent {
            style.set_font_size(FontSize::new(size));
        }
        InheritedStyle::default().descend(&style, Arc::new(HashMap::new()))
    }

    fn font_size(cascade: Cascade<DeclaredLength>, parent: Option<f32>) -> Option<f32> {
        resolve_font_size(cascade, &under_parent(parent)).map(FontSize::value)
    }

    #[test]
    fn test_pixels_ignore_the_parent() {
        let declared = Cascade::Value(DeclaredLength::Pixels(9.0));
        assert_eq!(font_size(declared, Some(20.0)), Some(9.0));
    }

    #[test]
    fn test_percent_scales_the_parent_or_the_default() {
        let declared = Cascade::Value(DeclaredLength::Percent(150.0));
        assert_eq!(font_size(declared, Some(20.0)), Some(30.0));
        assert_eq!(font_size(declared, None), Some(21.0));
    }

    #[test]
    fn test_ems_scale_the_parent_or_the_default() {
        let declared = Cascade::Value(DeclaredLength::Ems(2.0));
        assert_eq!(font_size(declared, Some(20.0)), Some(40.0));
        assert_eq!(font_size(declared, None), Some(28.0));
    }

    #[test]
    fn test_rem_scales_the_root_not_the_parent() {
        let declared = Cascade::Value(DeclaredLength::Rem(2.0));
        assert_eq!(font_size(declared, Some(20.0)), Some(28.0));
    }

    #[test]
    fn test_calc_sums_percent_and_ems_of_the_parent_pixels_and_rem_of_the_root() {
        let declared = Cascade::Value(DeclaredLength::Calc {
            percent: 50.0,
            px: 2.0,
            ems: 0.25,
            rem: 1.0,
        });
        // (50% + 0.25em) of 20 = 15, + 2px, + 1rem of 14.
        assert_eq!(font_size(declared, Some(20.0)), Some(31.0));
        // Without a parent both relative terms use the default 14: 10.5 + 2 + 14.
        assert_eq!(font_size(declared, None), Some(26.5));
    }

    #[test]
    fn test_auto_not_declared_and_inherit_take_the_parent_size() {
        for cascade in [
            Cascade::Value(DeclaredLength::Auto),
            Cascade::NotDeclared,
            Cascade::Inherit,
        ] {
            assert_eq!(font_size(cascade, Some(20.0)), Some(20.0));
            assert_eq!(font_size(cascade, None), None);
        }
    }

    #[test]
    fn test_initial_resets_to_the_default_size() {
        assert_eq!(
            font_size(Cascade::Initial, Some(20.0)),
            Some(DEFAULT_FONT_SIZE)
        );
    }

    #[test]
    fn test_cascade_from_prefers_the_keyword_over_the_value() {
        assert_eq!(
            cascade_from(Some(CssWideKeyword::Inherit), Some(1)),
            Cascade::Inherit
        );
        assert_eq!(
            cascade_from(Some(CssWideKeyword::Initial), Some(1)),
            Cascade::Initial
        );
        assert_eq!(cascade_from(None, Some(1)), Cascade::Value(1));
        assert_eq!(cascade_from::<i32>(None, None), Cascade::NotDeclared);
    }

    #[test]
    fn test_resolve_takes_the_value_then_the_parent_and_initial_clears() {
        assert_eq!(resolve(Cascade::Value(1), Some(&2)), Some(1));
        assert_eq!(resolve(Cascade::NotDeclared, Some(&2)), Some(2));
        assert_eq!(resolve(Cascade::Inherit, Some(&2)), Some(2));
        assert_eq!(resolve(Cascade::Initial, Some(&2)), None);
    }
}
