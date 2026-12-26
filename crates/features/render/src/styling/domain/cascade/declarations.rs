//! What one run of declarations sets, how a later run overlays it, what an invalid `var()`
//! unsets, and the resolution of the result for one element.

use super::super::computed_style::ComputedStyle;
use super::super::values::{StyleWeight, WhiteSpace};
use super::declared_length::DeclaredLength;
use super::declared_lengths::DeclaredLengths;
use super::declared_lengths_apply::FontSizeBases;
use super::declared_parts::{Cascade, CssWideKeyword, DeclaredValues, SubDeclarations};
use super::grid_ends::GridEnds;
use super::inherited::{DEFAULT_FONT_SIZE, InheritedStyle};
use cranky_config::domain::{FontFamily, FontSize};
use cranky_primitives::TextAlign;
use cranky_primitives::color::DrawingColor;
use cranky_primitives::cursor::CursorShape;
use std::sync::Arc;

/// The eight properties this renderer treats as naturally inherited, each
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
    pub(crate) font_weight: Option<CssWideKeyword>,
    pub(crate) text_align: Option<CssWideKeyword>,
    pub(crate) cursor: Option<CssWideKeyword>,
    pub(crate) white_space: Option<CssWideKeyword>,
}

impl InheritableKeywords {
    /// Whether any property carried a keyword.
    pub(super) const fn any(self) -> bool {
        self.color.is_some()
            || self.accent_color.is_some()
            || self.font_family.is_some()
            || self.font_size.is_some()
            || self.font_weight.is_some()
            || self.text_align.is_some()
            || self.cursor.is_some()
            || self.white_space.is_some()
    }
}

/// The values one or more declarations set, before inheritance and `em`/`rem` are resolved.
///
/// The eight inheritable properties keep their CSS-wide keyword, and every length and grid line
/// end is kept on its own, so a later declaration overrides only what it names. Everything
/// else is in `rest`; the lengths `rest` also carries are overwritten by `lengths`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Declarations {
    rest: ComputedStyle,
    color: Cascade<DrawingColor>,
    accent_color: Cascade<DrawingColor>,
    font_family: Cascade<Arc<str>>,
    font_size: Cascade<DeclaredLength>,
    font_weight: Cascade<StyleWeight>,
    text_align: Cascade<TextAlign>,
    cursor: Cascade<CursorShape>,
    white_space: Cascade<WhiteSpace>,
    lengths: DeclaredLengths,
    grid_ends: GridEnds,
}

impl Declarations {
    /// Builds the declarations from the parsed `values` and the `apart` ones.
    #[must_use]
    pub(crate) fn from_parts(values: DeclaredValues, apart: SubDeclarations) -> Self {
        let (computed, keywords) = values.into_parts();
        let (font_size_declared, lengths, grid_ends) = apart.into_parts();
        let font_family = computed
            .font_family()
            .map(|family| Arc::from(family.as_str()));
        Self {
            color: cascade_from(keywords.color, computed.color().cloned()),
            accent_color: cascade_from(keywords.accent_color, computed.accent_color().cloned()),
            font_family: cascade_from(keywords.font_family, font_family),
            font_size: font_size_cascade(keywords.font_size, font_size_declared, &computed),
            font_weight: cascade_from(keywords.font_weight, computed.font_weight),
            text_align: cascade_from(keywords.text_align, computed.text_align()),
            cursor: cascade_from(keywords.cursor, computed.cursor()),
            white_space: cascade_from(keywords.white_space, computed.white_space),
            rest: computed,
            lengths,
            grid_ends,
        }
    }

    /// The declarations of a plain `style` with no keyword and nothing kept apart, for tests.
    #[cfg(test)]
    pub(crate) fn plain(style: ComputedStyle) -> Self {
        let values = DeclaredValues::new(style, InheritableKeywords::default());
        Self::from_parts(values, SubDeclarations::default())
    }

    /// Overlays later declarations on these: each property `later` declares, by value or
    /// CSS-wide keyword, replaces this one.
    pub(crate) fn merge_with(&mut self, later: &Self) {
        self.rest.merge_with(&later.rest);
        self.color.override_with(&later.color);
        self.accent_color.override_with(&later.accent_color);
        self.font_family.override_with(&later.font_family);
        self.font_size.override_with(&later.font_size);
        self.font_weight.override_with(&later.font_weight);
        self.text_align.override_with(&later.text_align);
        self.cursor.override_with(&later.cursor);
        self.white_space.override_with(&later.white_space);
        self.lengths.merge_with(&later.lengths);
        self.grid_ends.merge_with(&later.grid_ends);
    }

    /// Unsets everything the declaration of `property` names, as CSS does for one whose
    /// `var()` does not resolve: an inherited property takes the parent's value, and any
    /// other has none. An unknown name, and `border-image`, unset nothing.
    pub(crate) fn unset(&mut self, property: &str) {
        match property {
            "color" => self.color = Cascade::Inherit,
            "accent-color" => self.accent_color = Cascade::Inherit,
            "font-family" => self.font_family = Cascade::Inherit,
            "font-size" => self.font_size = Cascade::Inherit,
            "font-weight" => self.font_weight = Cascade::Inherit,
            "text-align" => self.text_align = Cascade::Inherit,
            "cursor" => self.cursor = Cascade::Inherit,
            "white-space" => self.white_space = Cascade::Inherit,
            _ => self.unset_uninherited(property),
        }
    }

    /// Unsets a property that does not inherit, wherever its values are kept.
    fn unset_uninherited(&mut self, property: &str) {
        self.rest.unset(property);
        self.lengths.unset(property);
        self.grid_ends.unset(property);
    }

    /// Resolves inheritance and `em`/`rem` into a computed style: a property left
    /// `NotDeclared` (or `inherit`) takes the parent's value, `initial` resets it, and a
    /// declared value always wins. Font-size resolves first, since every other length's `em`
    /// is relative to this element's own.
    #[must_use]
    pub(crate) fn resolve(mut self, inherited: &InheritedStyle) -> ComputedStyle {
        let mut computed = std::mem::take(&mut self.rest);
        self.resolve_inheritable(&mut computed, inherited);
        self.resolve_font_relative(&mut computed, inherited);
        self.grid_ends.apply(&mut computed);
        computed
    }

    /// Sets color, accent color, font family and weight, text alignment, cursor and white space
    /// on `computed`, each from the cascade or else the parent's value.
    fn resolve_inheritable(&mut self, computed: &mut ComputedStyle, inherited: &InheritedStyle) {
        computed.color = resolve(std::mem::take(&mut self.color), inherited.color());
        computed.accent_color = resolve(
            std::mem::take(&mut self.accent_color),
            inherited.accent_color(),
        );
        computed.font_family = resolve(
            std::mem::take(&mut self.font_family),
            inherited.font_family(),
        )
        .map(|family| FontFamily::new(family.to_string()));
        computed.font_weight = resolve_font_weight(self.font_weight, inherited);
        computed.text_align = resolve(self.text_align, inherited.text_align().as_ref());
        computed.cursor = resolve(self.cursor, inherited.cursor().as_ref());
        computed.white_space = resolve(self.white_space, inherited.white_space().as_ref());
    }

    /// Resolves this element's own font-size onto `computed`, then every other length against
    /// it: the `em` base is that font-size when resolved, else the same fallback the renderer
    /// uses when painting an element with no font-size anywhere in its ancestry.
    fn resolve_font_relative(&self, computed: &mut ComputedStyle, inherited: &InheritedStyle) {
        let own_font_size = resolve_font_size(self.font_size, inherited);
        computed.font_size = own_font_size;
        let em_base = own_font_size.unwrap_or(FontSize::new(DEFAULT_FONT_SIZE));
        self.lengths.apply(
            computed,
            FontSizeBases::new(em_base, inherited.root_font_size()),
        );
    }
}

/// The cascade a value and the keyword found beside it give.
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

/// `font-weight` as a number: `bolder` and `lighter` are taken from the parent's weight (normal
/// when no ancestor declares one), and `initial` leaves it undeclared, which is normal.
fn resolve_font_weight(
    cascade: Cascade<StyleWeight>,
    inherited: &InheritedStyle,
) -> Option<StyleWeight> {
    let parent = inherited.font_weight();
    match cascade {
        Cascade::Value(declared) => Some(declared.against(parent)),
        Cascade::NotDeclared | Cascade::Inherit => parent.map(StyleWeight::Absolute),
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
