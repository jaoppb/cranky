//! The per-rule declared style the cascade folds, and its collapse for one element: custom
//! properties first, then each declaration in cascade order with its `var()` substituted.

use super::super::computed_style::ComputedStyle;
use super::declarations::Declarations;
use super::declared_parts::{DeclaredValues, SubDeclarations, VarDeclarations, VarUse};
use super::inherited::InheritedStyle;
use super::var_substitution::substitute_vars;
use crate::styling::ports::PropertyReparser;
use std::collections::HashMap;
use std::sync::Arc;

/// One step of the cascade: declarations already parsed, or one whose `var()` needs the
/// element's custom properties before it can be.
#[derive(Debug)]
enum Step {
    Values(Box<Declarations>),
    Var(VarUse),
}

/// Declarations in cascade order, lowest priority first, with the custom properties they set.
///
/// A `var()` use cannot be parsed until the element's inherited custom properties are known, so
/// it keeps its place among the parsed declarations until `collapse`.
#[derive(Debug, Clone, Default)]
pub(crate) struct DeclaredStyle {
    steps: Vec<Arc<Step>>,
    custom_properties: Vec<Arc<HashMap<String, String>>>,
}

impl DeclaredStyle {
    /// Builds a `DeclaredStyle` from already-parsed `values`, the declarations kept `apart`
    /// from them (lengths and grid line ends) and the `vars`, whose `var()` uses come after.
    #[must_use]
    pub(crate) fn from_parts(
        values: DeclaredValues,
        apart: SubDeclarations,
        vars: VarDeclarations,
    ) -> Self {
        let (custom_properties, uses) = vars.into_parts();
        let parsed = Step::Values(Box::new(Declarations::from_parts(values, apart)));
        let steps = std::iter::once(parsed)
            .chain(uses.into_iter().map(Step::Var))
            .map(Arc::new)
            .collect();
        let custom_properties = (!custom_properties.is_empty())
            .then(|| Arc::new(custom_properties))
            .into_iter()
            .collect();
        Self {
            steps,
            custom_properties,
        }
    }

    /// The style of one `var()` use, which declares nothing until it is substituted.
    #[must_use]
    pub(crate) fn from_var(used: VarUse) -> Self {
        Self {
            steps: vec![Arc::new(Step::Var(used))],
            custom_properties: Vec::new(),
        }
    }

    /// Appends a later rule's declarations, which therefore override these, and overlays its
    /// custom properties on these.
    pub(crate) fn merge_with(&mut self, other: &Self) {
        self.steps.extend(other.steps.iter().cloned());
        self.custom_properties
            .extend(other.custom_properties.iter().cloned());
    }

    /// Resolves the element's custom properties, applies every declaration in order, each
    /// `var()` substituted and parsed by `reparser` like a written value, and then resolves
    /// inheritance and `em`/`rem`.
    #[must_use]
    pub(crate) fn collapse(
        self,
        inherited: &InheritedStyle,
        reparser: &dyn PropertyReparser,
    ) -> (ComputedStyle, InheritedStyle) {
        let own_custom = own_custom_properties(&self.custom_properties, inherited);
        let mut declarations = Declarations::default();
        let substitution = Substitution {
            custom: &own_custom,
            reparser,
        };
        for step in &self.steps {
            apply_step(&mut declarations, step, substitution);
        }
        let computed = declarations.resolve(inherited);
        let next_inherited = inherited.descend(&computed, own_custom);
        (computed, next_inherited)
    }
}

/// What a `var()` use is resolved with: the element's custom properties, and the parser for the
/// substituted text.
#[derive(Clone, Copy)]
struct Substitution<'element> {
    custom: &'element HashMap<String, String>,
    reparser: &'element dyn PropertyReparser,
}

impl Substitution<'_> {
    /// What `used` declares once substituted and parsed, `None` when a `var()` does not
    /// resolve or the result is not a value of its property.
    fn parse(self, used: &VarUse) -> Option<Declarations> {
        substitute_vars(used.value(), self.custom)
            .and_then(|value| self.reparser.reparse(used.property(), &value))
    }
}

/// Applies `step` over `declarations`; a `var()` use that gives nothing unsets what it names.
fn apply_step(declarations: &mut Declarations, step: &Step, substitution: Substitution<'_>) {
    let used = match step {
        Step::Values(values) => return declarations.merge_with(values),
        Step::Var(used) => used,
    };
    match substitution.parse(used) {
        Some(values) => declarations.merge_with(&values),
        None => declarations.unset(used.property()),
    }
}

/// The custom properties this element's children resolve `var()` against: the parent's,
/// overridden by whatever this element declared (`declared`, a later map winning). An element
/// that declares none, or only what it inherits already (the built-in palette, which every
/// element matches), shares the parent's map instead of copying it.
fn own_custom_properties(
    declared: &[Arc<HashMap<String, String>>],
    inherited: &InheritedStyle,
) -> Arc<HashMap<String, String>> {
    let parent = inherited.custom_properties();
    let changes_nothing = declared
        .iter()
        .flat_map(|layer| layer.iter())
        .all(|(name, value)| parent.get(name) == Some(value));
    if changes_nothing {
        return Arc::clone(parent);
    }
    let mut merged = (**parent).clone();
    for layer in declared {
        merged.extend(
            layer
                .iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        );
    }
    Arc::new(merged)
}

#[cfg(test)]
mod tests {
    use super::super::declared_parts::VarUse;
    use super::*;
    use crate::styling::domain::{
        CssWideKeyword, DeclaredLength, DeclaredLengths, InheritableKeywords,
    };
    use cranky_config::domain::FontSize;
    use cranky_primitives::color::DrawingColor;

    struct NoopReparser;
    impl PropertyReparser for NoopReparser {
        fn reparse(&self, _name: &str, _value: &str) -> Option<Declarations> {
            None
        }
    }

    /// A reparser that reads only `background-color`, as a color.
    struct BackgroundReparser;
    impl PropertyReparser for BackgroundReparser {
        fn reparse(&self, name: &str, value: &str) -> Option<Declarations> {
            (name == "background-color").then(|| Declarations::plain(background(value)))
        }
    }

    /// The style whose background is `value`.
    fn background(value: &str) -> ComputedStyle {
        let mut style = ComputedStyle::default();
        style.set_background(DrawingColor::parse(value.trim()).unwrap());
        style
    }

    fn color(hex: &str) -> DrawingColor {
        DrawingColor::parse(hex).unwrap()
    }

    fn declared(computed: ComputedStyle, keywords: InheritableKeywords) -> DeclaredStyle {
        DeclaredStyle::from_parts(
            DeclaredValues::new(computed, keywords),
            SubDeclarations::default(),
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
            SubDeclarations::new(Some(DeclaredLength::Ems(1.5)), DeclaredLengths::default()),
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
            SubDeclarations::new(Some(DeclaredLength::Rem(2.0)), DeclaredLengths::default()),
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
            SubDeclarations::new(None, lengths),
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
            SubDeclarations::default(),
            VarDeclarations::new(custom, Vec::new()),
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
        let used = VarUse::new("background-color".to_string(), "var(--bg)".to_string());

        let style = DeclaredStyle::from_parts(
            DeclaredValues::new(ComputedStyle::default(), InheritableKeywords::default()),
            SubDeclarations::default(),
            VarDeclarations::new(HashMap::new(), vec![used]),
        );
        let inherited =
            InheritedStyle::default().descend(&ComputedStyle::default(), Arc::new(custom));

        let (computed, _) = style.collapse(&inherited, &BackgroundReparser);
        assert_eq!(
            computed.background(),
            Some(&DrawingColor::parse("#7aa2f7").unwrap())
        );
    }

    /// A style declaring the custom properties `pairs`.
    fn with_custom(pairs: &[(&str, &str)]) -> DeclaredStyle {
        let custom = pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect();
        DeclaredStyle::from_parts(
            DeclaredValues::new(ComputedStyle::default(), InheritableKeywords::default()),
            SubDeclarations::default(),
            VarDeclarations::new(custom, Vec::new()),
        )
    }

    fn inheriting(pairs: &[(&str, &str)]) -> InheritedStyle {
        with_custom(pairs)
            .collapse(&InheritedStyle::default(), &NoopReparser)
            .1
    }

    #[test]
    fn test_redeclaring_what_is_inherited_shares_the_parents_map() {
        let parent = inheriting(&[("--bg", "#111111"), ("--fg", "#eeeeee")]);

        let (_, child) = with_custom(&[("--bg", "#111111")]).collapse(&parent, &NoopReparser);

        assert!(Arc::ptr_eq(
            child.custom_properties(),
            parent.custom_properties()
        ));
    }

    #[test]
    fn test_a_changed_property_overrides_and_keeps_the_rest() {
        let parent = inheriting(&[("--bg", "#111111"), ("--fg", "#eeeeee")]);
        let mut style = with_custom(&[("--bg", "#222222")]);
        style.merge_with(&with_custom(&[("--bg", "#333333"), ("--new", "1px")]));

        let (_, child) = style.collapse(&parent, &NoopReparser);

        let custom = child.custom_properties();
        assert_eq!(custom.get("--bg").map(String::as_str), Some("#333333"));
        assert_eq!(custom.get("--fg").map(String::as_str), Some("#eeeeee"));
        assert_eq!(custom.get("--new").map(String::as_str), Some("1px"));
    }

    #[test]
    fn test_a_later_rule_restoring_the_inherited_value_still_wins() {
        let parent = inheriting(&[("--bg", "#111111")]);
        let mut style = with_custom(&[("--bg", "#222222")]);
        style.merge_with(&with_custom(&[("--bg", "#111111")]));

        let (_, child) = style.collapse(&parent, &NoopReparser);

        assert_eq!(
            child.custom_properties().get("--bg").map(String::as_str),
            Some("#111111")
        );
    }
}
