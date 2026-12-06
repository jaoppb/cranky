//! Matched rules and their fold into one declared style, highest priority last.

use super::declared_style::DeclaredStyle;
use super::priority::{CascadeOrigin, RulePriority, RuleRank};

/// One declaration set that matched an element, tagged with its full cascade
/// priority. `fold_matches` sorts these into cascade order and applies them.
#[derive(Debug, Clone)]
pub(crate) struct MatchedRule {
    priority: RulePriority,
    style: DeclaredStyle,
}

impl MatchedRule {
    #[must_use]
    pub(crate) const fn new(priority: RulePriority, style: DeclaredStyle) -> Self {
        Self { priority, style }
    }
}

/// Applies the CSS cascade, short of inheritance.
///
/// Sorts matches into ascending priority and folds them via
/// `DeclaredStyle::merge_with`, so the highest-priority match — by
/// importance, then layer, then specificity, then source order — wins.
/// Inheritance is resolved separately, by `DeclaredStyle::collapse`, once
/// the caller has a value to inherit from.
#[must_use]
pub(crate) fn fold_matches(mut matches: Vec<MatchedRule>) -> DeclaredStyle {
    matches.sort_by_key(|matched| matched.priority);
    let mut result = DeclaredStyle::default();
    for matched in &matches {
        result.merge_with(&matched.style);
    }
    result
}

/// One rule's match against an element, before cross-sheet layer and sheet
/// position are known.
///
/// Produced by `ParsedStyleSheetPort::matching_rules`, which only knows
/// about its own sheet's rules and their source order.
#[derive(Debug, Clone)]
pub struct RuleMatch {
    rank: RuleRank,
    style: DeclaredStyle,
}

impl RuleMatch {
    #[must_use]
    pub(crate) const fn new(rank: RuleRank, style: DeclaredStyle) -> Self {
        Self { rank, style }
    }

    /// Attaches this match's position in the cascade — its layer, and which
    /// sheet (among however many are composed together) it came from —
    /// producing a fully-ordered `MatchedRule` ready to fold.
    #[must_use]
    pub(crate) fn into_matched(self, origin: CascadeOrigin) -> MatchedRule {
        MatchedRule::new(RulePriority::new(self.rank, origin), self.style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::render::styling::domain::cascade::declared_parts::{
        DeclaredValues, FontRelativeLengths, VarDeclarations,
    };
    use crate::features::render::styling::domain::cascade::declared_style::InheritableKeywords;
    use crate::features::render::styling::domain::cascade::inherited::InheritedStyle;
    use crate::features::render::styling::domain::cascade::priority::Specificity;
    use crate::features::render::styling::domain::cascade::priority::{
        CascadeOrigin, Importance, Layer, RuleRank,
    };
    use crate::features::render::styling::domain::computed_style::ComputedStyle;
    use crate::features::render::styling::ports::PropertyReparser;
    use crate::shared::primitives::color::DrawingColor;

    struct NoopReparser;
    impl PropertyReparser for NoopReparser {
        fn reparse(&self, _name: &str, _value: &str) -> ComputedStyle {
            ComputedStyle::default()
        }
    }

    fn style_with_color(hex: &str) -> DeclaredStyle {
        let mut style = ComputedStyle::default();
        style.set_color(DrawingColor::parse(hex).unwrap());
        DeclaredStyle::from_parts(
            DeclaredValues::new(style, InheritableKeywords::default()),
            FontRelativeLengths::default(),
            VarDeclarations::default(),
        )
    }

    #[test]
    fn test_higher_priority_wins_regardless_of_vec_order() {
        let low = MatchedRule::new(
            RulePriority::new(
                RuleRank::new(Importance::Normal, Specificity::new(0, 1, 0), 0),
                CascadeOrigin::new(Layer::BASE, 0),
            ),
            style_with_color("#111111"),
        );
        let high = MatchedRule::new(
            RulePriority::new(
                RuleRank::new(Importance::Normal, Specificity::new(0, 0, 0), 0),
                CascadeOrigin::new(Layer::MODULE, 0),
            ),
            style_with_color("#eeeeee"),
        );
        // low pushed after high: fold must still resolve by priority, not vec order.
        let (result, _) = fold_matches(vec![high.clone(), low.clone()])
            .collapse(&InheritedStyle::default(), &NoopReparser);
        let (expected, _) =
            fold_matches(vec![low, high]).collapse(&InheritedStyle::default(), &NoopReparser);
        assert_eq!(result, expected);
        assert_eq!(
            result.color(),
            Some(&DrawingColor::parse("#eeeeee").unwrap())
        );
    }
}
