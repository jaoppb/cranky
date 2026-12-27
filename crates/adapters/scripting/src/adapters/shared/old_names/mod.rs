//! Finds the deprecated names a script's source uses, reading it as tokens so that what a
//! comment or a string says does not count. Both engines go through here, and it sees branches
//! that never run. A name a script builds at run time is not found, and a variable the script
//! itself calls `bar` is taken for the global.
use cranky_module_runtime::ports::DeprecatedName;
use std::collections::BTreeSet;

mod tokens;

pub(in crate::adapters) use tokens::Syntax;
use tokens::{Token, tokens};

/// The deprecated names `source`, written in `syntax`, uses.
pub(in crate::adapters) fn old_names(source: &str, syntax: Syntax) -> BTreeSet<DeprecatedName> {
    let tokens = tokens(source, syntax);
    (0..tokens.len())
        .filter_map(|index| old_name_at(&tokens, index))
        .collect()
}

/// The deprecated name the token at `at` completes, if it is one.
fn old_name_at(tokens: &[Token<'_>], index: usize) -> Option<DeprecatedName> {
    let word = tokens.get(index)?.word()?;
    let owner = |back: usize| {
        let dot = tokens.get(index.checked_sub(back.checked_sub(1)?)?)?;
        let name = tokens.get(index.checked_sub(back)?)?.word();
        (*dot == Token::Dot).then_some(name).flatten()
    };
    match (word, owner(2)) {
        ("bars", Some("config")) => Some(DeprecatedName::ConfigList),
        ("bars", Some("signals")) => Some(DeprecatedName::SignalTable),
        ("bar", Some("sys")) => Some(DeprecatedName::SysCommand),
        ("bar", Some("action")) if owner(4) == Some("ui") => Some(DeprecatedName::Action),
        ("bar", None) => is_global(tokens, index).then_some(DeprecatedName::Global),
        _ => None,
    }
}

/// Whether the `bar` at `at` is read as a variable: not a field of something else, not the key
/// of a table or map, and not being assigned.
fn is_global(tokens: &[Token<'_>], index: usize) -> bool {
    let field = index
        .checked_sub(1)
        .and_then(|before| tokens.get(before))
        .is_some_and(|before| matches!(before, Token::Dot));
    let next = index.checked_add(1).and_then(|after| tokens.get(after));
    !field && !matches!(next, Some(Token::Assign | Token::Colon))
}

#[cfg(test)]
mod tests {
    use super::*;
    use DeprecatedName::{Action, ConfigList, Global, SignalTable, SysCommand};

    fn found(source: &str, syntax: Syntax) -> Vec<DeprecatedName> {
        old_names(source, syntax).into_iter().collect()
    }

    #[test]
    fn test_every_old_name_is_found_in_both_syntaxes() {
        let source = r#"
            x = bar.name .. tostring(config.bars) .. tostring(signals.bars)
            sys.bar("hide", "a")
            y = ui.action.bar("show", "a")
        "#;
        let all = [Global, ConfigList, SignalTable, SysCommand, Action];

        assert_eq!(found(source, Syntax::Lua), all);
        assert_eq!(found(source, Syntax::Rhai), all);
    }

    #[test]
    fn test_comments_and_strings_do_not_count_in_lua() {
        let source = "-- bar.name\n--[==[ sys.bar ]==]\nlocal a = \"bar\" .. 'config.bars \\' bar'\n\
                      local b = [[ signals.bars ]]\n";

        assert_eq!(found(source, Syntax::Lua), []);
    }

    #[test]
    fn test_comments_and_strings_do_not_count_in_rhai() {
        let source = "// bar.name\n/* sys.bar /* bar */ config.bars */\n\
                      let a = \"bar \\\" bar\"; let b = 'b'; let c = `the bar ${\"bar\"}`;";

        assert_eq!(found(source, Syntax::Rhai), []);
    }

    #[test]
    fn test_code_inside_a_rhai_interpolation_counts() {
        assert_eq!(
            found("let a = `on ${ #{n: bar.name}.n }`;", Syntax::Rhai),
            [Global]
        );
        assert_eq!(found("let a = `${1}` + bar.name;", Syntax::Rhai), [Global]);
    }

    #[test]
    fn test_a_key_a_field_and_an_assignment_are_not_the_global() {
        let lua = "local t = { bar = 1 } t.bar = 2 print(options.bar, t:bar()) surface.bar()";
        let rhai = "let t = #{ bar: 1 }; t.bar = 2; let bar = 3;";

        assert_eq!(found(lua, Syntax::Lua), []);
        assert_eq!(found(rhai, Syntax::Rhai), []);
    }

    #[test]
    fn test_a_comparison_and_a_concatenation_still_read_the_global() {
        assert_eq!(found("if bar == nil then end", Syntax::Lua), [Global]);
        assert_eq!(found("x = 'a' ..bar.name", Syntax::Lua), [Global]);
        assert_eq!(found("x = surface.name", Syntax::Lua), []);
    }
}
