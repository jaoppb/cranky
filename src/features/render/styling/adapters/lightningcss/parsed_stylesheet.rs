//! One parsed stylesheet: its rules plus a selector index used to find the rules that can
//! match an element, and the re-parse of a single declaration once its `var()` references
//! have been substituted.

use super::properties::parse_property_list;
use crate::features::render::styling::domain::{
    CascadeOrigin, ComputedStyle, ElementQuery, InheritedStyle, Layer, RuleEntry, RuleIndex,
    RuleMatch, RuleRank, StyleSheetName, fold_matches, matches_selector, selector_specificity,
};
use crate::features::render::styling::ports::{ParsedStyleSheetPort, PropertyReparser};
use lightningcss::rules::CssRule;
use lightningcss::stylesheet::{ParserOptions, StyleSheet};

pub(crate) struct LightningParsedStyleSheet {
    name: StyleSheetName,
    rules: Vec<RuleEntry>,
    index: RuleIndex,
}

impl LightningParsedStyleSheet {
    #[must_use]
    pub(crate) fn new(name: StyleSheetName, rules: Vec<RuleEntry>) -> Self {
        let index = RuleIndex::build(&rules);
        Self { name, rules, index }
    }
}

impl ParsedStyleSheetPort for LightningParsedStyleSheet {
    fn name(&self) -> &StyleSheetName {
        &self.name
    }

    fn resolve_style(
        &self,
        query: &ElementQuery<'_>,
        inherited: &InheritedStyle,
    ) -> (ComputedStyle, InheritedStyle) {
        // Single sheet: layer and sheet index are irrelevant since every
        // match shares them, so importance/specificity/source-order alone
        // decide the outcome.
        let matched = self
            .matching_rules(query)
            .into_iter()
            .map(|rule_match| rule_match.into_matched(CascadeOrigin::new(Layer::BASE, 0)))
            .collect();
        let (result, next_inherited) =
            fold_matches(matched).collapse(inherited, &LightningPropertyReparser);

        tracing::trace!(
            stylesheet = %self.name.as_str(),
            tag = %query.tag(),
            id = ?query.id().map(crate::features::render::styling::domain::ElementId::as_str),
            classes = ?query.classes().iter().map(crate::features::render::styling::domain::ClassName::as_str).collect::<Vec<_>>(),
            has_bg = result.background().is_some(),
            has_color = result.color().is_some(),
            "Resolved style for query"
        );

        (result, next_inherited)
    }

    fn matching_rules(&self, query: &ElementQuery<'_>) -> Vec<RuleMatch> {
        // The index narrows to rules that *could* match based on the
        // element's own id/classes/tag; the full selector walk below (still
        // needed for ancestors, pseudo-classes and `:not()`) runs only on
        // that narrowed set instead of every rule in the sheet.
        self.index
            .candidates(query)
            .into_iter()
            .filter_map(|index| {
                let rule = self.rules.get(index)?;
                // A rule can list several comma-separated selectors sharing
                // one declaration block; only matching ones count, and among
                // those the most specific governs (per-selector specificity,
                // same declarations either way).
                let specificity = rule
                    .selectors
                    .iter()
                    .filter(|sel| matches_selector(sel, query))
                    .map(selector_specificity)
                    .max()?;
                let source_order = u32::try_from(index).unwrap_or(u32::MAX);
                Some(RuleMatch::new(
                    RuleRank::new(rule.importance, specificity, source_order),
                    rule.style.clone(),
                ))
            })
            .collect()
    }
}

/// Re-parses one declaration by wrapping it in a throwaway rule.
///
/// Runs it back through the ordinary property pipeline — the same one
/// every other declaration in a sheet already goes through. The selector
/// doesn't matter; nothing here ever matches it against an element.
#[derive(Debug)]
pub struct LightningPropertyReparser;

impl PropertyReparser for LightningPropertyReparser {
    fn reparse(&self, name: &str, value: &str) -> ComputedStyle {
        let css = format!("x{{{name}:{value};}}");
        let Ok(sheet) = StyleSheet::parse(&css, ParserOptions::default()) else {
            return ComputedStyle::default();
        };
        let Some(CssRule::Style(rule)) = sheet.rules.0.first() else {
            return ComputedStyle::default();
        };
        parse_property_list(&rule.declarations.declarations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reparses_a_substituted_declaration() {
        let reparser = LightningPropertyReparser;
        let style = reparser.reparse("background-color", "#7aa2f7");
        assert!(style.background().is_some());
    }

    #[test]
    fn test_invalid_declaration_yields_default() {
        let reparser = LightningPropertyReparser;
        let style = reparser.reparse("not-a-real-property", "nonsense(((");
        assert_eq!(style, ComputedStyle::default());
    }
}
