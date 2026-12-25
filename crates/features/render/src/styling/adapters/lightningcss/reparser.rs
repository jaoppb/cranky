//! Parses one declaration whose `var()` references have been substituted, and remembers what it
//! gave: the cascade asks for every such declaration of every element on every resolve.

use super::properties::reparsed_declarations;
use crate::styling::domain::Declarations;
use crate::styling::ports::PropertyReparser;
use lightningcss::rules::CssRule;
use lightningcss::stylesheet::{ParserOptions, StyleSheet};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// How many parsed values are remembered before the memory starts over. A module's sheets hold
/// far fewer; the bound is for custom properties whose values never repeat.
const CAPACITY: usize = 1024;

/// What was parsed so far, by property and then by value, so that a lookup allocates nothing.
#[derive(Debug, Default)]
struct Memory {
    parsed: HashMap<String, HashMap<String, Option<Declarations>>>,
    len: usize,
}

impl Memory {
    fn get(&self, name: &str, value: &str) -> Option<&Option<Declarations>> {
        self.parsed.get(name)?.get(value)
    }

    fn remember(&mut self, (name, value): (&str, &str), declared: Option<Declarations>) {
        if self.len >= CAPACITY {
            self.parsed.clear();
            self.len = 0;
        }
        let values = self.parsed.entry(name.to_string()).or_default();
        if values.insert(value.to_string(), declared).is_none() {
            self.len = self.len.saturating_add(1);
        }
    }
}

/// Re-parses one declaration by wrapping it in a throwaway rule, once per property and value.
///
/// The result depends on nothing but the two strings, so it never goes stale.
#[derive(Debug, Default)]
pub(crate) struct LightningPropertyReparser {
    memory: Mutex<Memory>,
}

impl LightningPropertyReparser {
    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `name: value` declares: as remembered, else from `parse`, which is then remembered.
    fn remembered(
        &self,
        (name, value): (&str, &str),
        parse: impl FnOnce() -> Option<Declarations>,
    ) -> Option<Declarations> {
        let known = self.memory().get(name, value).cloned();
        known.unwrap_or_else(|| {
            let declared = parse();
            self.memory().remember((name, value), declared.clone());
            declared
        })
    }

    /// How many values are remembered.
    #[cfg(test)]
    pub(crate) fn remembered_len(&self) -> usize {
        self.memory().len
    }
}

impl PropertyReparser for LightningPropertyReparser {
    fn reparse(&self, name: &str, value: &str) -> Option<Declarations> {
        self.remembered((name, value), || parse_declaration(name, value))
    }
}

/// Runs `name: value` back through the ordinary property pipeline, the same one every other
/// declaration in a sheet goes through. The selector doesn't matter; nothing here ever matches it
/// against an element.
fn parse_declaration(name: &str, value: &str) -> Option<Declarations> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styling::domain::InheritedStyle;
    use std::cell::Cell;

    fn counted(reparser: &LightningPropertyReparser, value: &str, parses: &Cell<u32>) -> bool {
        let declared = reparser.remembered(("background-color", value), || {
            parses.set(parses.get().saturating_add(1));
            parse_declaration("background-color", value)
        });
        declared.is_some()
    }

    #[test]
    fn test_reparses_a_substituted_declaration() {
        let reparser = LightningPropertyReparser::default();
        let style = reparser.reparse("background-color", "#7aa2f7");
        let style = style.map(|values| values.resolve(&InheritedStyle::default()));
        assert!(style.is_some_and(|style| style.background().is_some()));
    }

    #[test]
    fn test_invalid_or_empty_value_declares_nothing() {
        let reparser = LightningPropertyReparser::default();
        let style = reparser.reparse("not-a-real-property", "nonsense(((");
        assert!(style.is_none());
        assert!(reparser.reparse("padding", "zzz(1)").is_none());
        assert!(reparser.reparse("flex", " ").is_none());
    }

    #[test]
    fn test_an_unchanged_value_is_parsed_once_and_another_is_parsed_again() {
        let reparser = LightningPropertyReparser::default();
        let parses = Cell::new(0);

        assert!(counted(&reparser, "#7aa2f7", &parses));
        assert!(counted(&reparser, "#7aa2f7", &parses));
        assert_eq!(parses.get(), 1);
        assert!(counted(&reparser, "#000000", &parses));
        assert_eq!(parses.get(), 2);
    }

    #[test]
    fn test_a_rejected_value_is_not_parsed_again() {
        let reparser = LightningPropertyReparser::default();
        let parses = Cell::new(0);

        assert!(!counted(&reparser, "zzz(1)", &parses));
        assert!(!counted(&reparser, "zzz(1)", &parses));
        assert_eq!(parses.get(), 1);
    }

    #[test]
    fn test_the_memory_starts_over_once_full() {
        let reparser = LightningPropertyReparser::default();
        for index in 0..CAPACITY {
            let _ = reparser.reparse("width", &format!("{index}px"));
        }
        assert_eq!(reparser.remembered_len(), CAPACITY);
        let _ = reparser.reparse("width", "5000px");
        assert_eq!(reparser.remembered_len(), 1);
    }
}
