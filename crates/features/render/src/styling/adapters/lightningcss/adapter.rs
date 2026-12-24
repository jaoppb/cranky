//! Parses a stylesheet with lightningcss into rule entries, keeping each rule's normal and
//! `!important` declarations, CSS-wide keywords, relative lengths and custom properties.
use super::bar_names::rewrite_bar_pseudo_classes;
use super::parsed_stylesheet::LightningParsedStyleSheet;
use super::properties::{
    declared_parts, detect_custom_property_declarations, detect_pending_var_properties,
    named_families,
};
use super::selector::compile_selector;
use crate::styling::domain::{
    DeclaredStyle, Importance, RuleEntry, StyleSheetName, StylingError, VarDeclarations, VarUse,
};
use crate::styling::ports::{CssParserPort, ParsedStyleSheetPort};
use lightningcss::error::{Error, ParserError};
use lightningcss::properties::Property;
use lightningcss::rules::CssRule;
use lightningcss::rules::style::StyleRule;
use lightningcss::stylesheet::{ParserOptions, StyleSheet};

/// Parses CSS source into a [`ParsedStyleSheetPort`]; the registry uses one to build every
/// module's stylesheets.
#[derive(Debug)]
pub struct LightningCssAdapter;

impl LightningCssAdapter {
    /// Creates the parser; it holds no state, so one instance serves every stylesheet.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Default for LightningCssAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl CssParserPort for LightningCssAdapter {
    fn parse_stylesheet(
        &self,
        name: StyleSheetName,
        css_source: &str,
    ) -> Result<Box<dyn ParsedStyleSheetPort>, StylingError> {
        log_parsing(&name, css_source);
        let rewritten = rewrite_bar_pseudo_classes(css_source);
        let stylesheet = StyleSheet::parse(&rewritten, ParserOptions::default())
            .map_err(|error| parse_failure(&name, &error))?;

        let mut rule_entries = Vec::new();
        let mut families = Vec::new();
        for style_rule in stylesheet.rules.0.iter().filter_map(as_style_rule) {
            families.extend(named_families(&style_rule.declarations.declarations));
            families.extend(named_families(
                &style_rule.declarations.important_declarations,
            ));
            push_rule_entries(style_rule, &mut rule_entries);
        }

        log_parsed(&name, rule_entries.len());
        Ok(Box::new(
            LightningParsedStyleSheet::new(name, rule_entries).with_named_families(families),
        ))
    }
}

/// The style rule `rule` is, or `None` for an at-rule or any other kind of rule.
const fn as_style_rule<'rule, 'i>(rule: &'rule CssRule<'i>) -> Option<&'rule StyleRule<'i>> {
    let CssRule::Style(style_rule) = rule else {
        return None;
    };
    Some(style_rule)
}

/// Appends the entries of one style rule: its `!important` half, then its normal half, each
/// only if it declares something.
fn push_rule_entries(style_rule: &StyleRule<'_>, rule_entries: &mut Vec<RuleEntry>) {
    let selectors: Vec<_> = style_rule
        .selectors
        .0
        .iter()
        .map(compile_selector)
        .collect();
    // Normal and !important declarations are cascaded separately
    // (importance outranks specificity), so they become distinct
    // rule entries sharing the same selectors. The normal half is read
    // first, as it always was, and entered last.
    let normal = declared_style(&style_rule.declarations.declarations);
    let important = declared_style(&style_rule.declarations.important_declarations);
    if let Some(style) = important {
        rule_entries.push(RuleEntry {
            selectors: selectors.clone(),
            style,
            importance: Importance::Important,
        });
    }
    if let Some(style) = normal {
        rule_entries.push(RuleEntry {
            selectors,
            style,
            importance: Importance::Normal,
        });
    }
}

/// What one half of a rule declares, or `None` when it declares no value, no CSS-wide keyword,
/// no custom property and no `var()` use. Each `var()` use keeps its place in source order
/// between the runs of declarations around it.
fn declared_style(declarations: &[Property<'_>]) -> Option<DeclaredStyle> {
    declarations
        .chunk_by(|first, second| var_use(first).is_none() && var_use(second).is_none())
        .filter_map(declared_chunk)
        .reduce(|mut style, later| {
            style.merge_with(&later);
            style
        })
}

/// The `var()` use `declaration` is, if it is one.
fn var_use(declaration: &Property<'_>) -> Option<VarUse> {
    detect_pending_var_properties(std::slice::from_ref(declaration)).pop()
}

/// The style of one `var()` use, or of a run of declarations that use none.
fn declared_chunk(chunk: &[Property<'_>]) -> Option<DeclaredStyle> {
    if let Some(used) = chunk.first().and_then(var_use) {
        return Some(DeclaredStyle::from_var(used));
    }
    let custom = detect_custom_property_declarations(chunk);
    let (values, apart) = declared_parts(chunk);
    (values.declares_something() || !custom.is_empty())
        .then(|| DeclaredStyle::from_parts(values, apart, VarDeclarations::new(custom, Vec::new())))
}

/// Logs that the sheet `name` is about to be parsed from `css_source`.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_parsing(name: &StyleSheetName, css_source: &str) {
    tracing::debug!(stylesheet = %name.as_str(), len = css_source.len(), "Parsing CSS stylesheet");
}

/// Logs that lightningcss rejected the sheet `name` and turns its `error` into a parser error.
fn parse_failure(name: &StyleSheetName, error: &Error<ParserError<'_>>) -> StylingError {
    tracing::error!(stylesheet = %name.as_str(), error = ?error, "Failed to parse CSS stylesheet");
    StylingError::ParserError(error.to_string())
}

/// Logs that the sheet `name` parsed into `rule_count` rule entries.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_parsed(name: &StyleSheetName, rule_count: usize) {
    tracing::debug!(stylesheet = %name.as_str(), rule_count = rule_count, "CSS stylesheet parsed successfully");
}
