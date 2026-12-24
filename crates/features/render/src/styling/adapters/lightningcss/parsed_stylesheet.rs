//! One parsed stylesheet: its rules plus a selector index used to find the rules that can
//! match an element, and the re-parse of a single declaration once its `var()` references
//! have been substituted.

use super::properties::reparsed_declarations;
use crate::styling::domain::{
    CascadeOrigin, ComputedStyle, Declarations, ElementQuery, InheritedStyle, Layer, RuleEntry,
    RuleIndex, RuleMatch, RuleRank, StyleSheetName, fold_matches, matches_selector,
    selector_specificity,
};
use crate::styling::ports::{ParsedStyleSheetPort, PropertyReparser};
use cranky_config::domain::FontFamily;
use lightningcss::rules::CssRule;
use lightningcss::stylesheet::{ParserOptions, StyleSheet};

pub(crate) struct LightningParsedStyleSheet {
    name: StyleSheetName,
    rules: Vec<RuleEntry>,
    index: RuleIndex,
    named_families: Vec<FontFamily>,
}

impl LightningParsedStyleSheet {
    #[must_use]
    pub(crate) fn new(name: StyleSheetName, rules: Vec<RuleEntry>) -> Self {
        let index = RuleIndex::build(&rules);
        Self {
            name,
            rules,
            index,
            named_families: Vec::new(),
        }
    }

    /// This sheet, naming `families`.
    #[must_use]
    pub(crate) fn with_named_families(mut self, families: Vec<FontFamily>) -> Self {
        self.named_families = families;
        self
    }
}

impl ParsedStyleSheetPort for LightningParsedStyleSheet {
    fn name(&self) -> &StyleSheetName {
        &self.name
    }

    fn named_font_families(&self) -> &[FontFamily] {
        &self.named_families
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
            id = ?query.id().map(crate::styling::domain::ElementId::as_str),
            classes = ?query.classes().iter().map(crate::styling::domain::ClassName::as_str).collect::<Vec<_>>(),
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
    fn reparse(&self, name: &str, value: &str) -> Option<Declarations> {
        // An empty value parses for some properties (`flex` reads it as `1`).
        if value.trim().is_empty() {
            return None;
        }
        let css = format!("x{{{name}:{value};}}");
        let sheet = StyleSheet::parse(&css, ParserOptions::default()).ok()?;
        let Some(CssRule::Style(rule)) = sheet.rules.0.first() else {
            return None;
        };
        reparsed_declarations(&rule.declarations.declarations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reparses_a_substituted_declaration() {
        let reparser = LightningPropertyReparser;
        let style = reparser.reparse("background-color", "#7aa2f7");
        let style = style.map(|values| values.resolve(&InheritedStyle::default()));
        assert!(style.is_some_and(|style| style.background().is_some()));
    }

    #[test]
    fn test_invalid_or_empty_value_declares_nothing() {
        let reparser = LightningPropertyReparser;
        let style = reparser.reparse("not-a-real-property", "nonsense(((");
        assert!(style.is_none());
        assert!(reparser.reparse("padding", "zzz(1)").is_none());
        assert!(reparser.reparse("flex", " ").is_none());
    }
}
