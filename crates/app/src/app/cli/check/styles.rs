//! The style sheets `config check` parses, and the problems with them.

use super::report::{Kind, Problem};
use cranky_assets as assets;
use cranky_env::domain::AppEnvironment;
use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::styling::ports::CssParserPort;
use std::collections::BTreeMap;
use std::path::Path;

/// The sheets to check, each with the modules and libraries that declare it, by name; `base` is always there,
/// as the bar always loads it.
pub(super) fn wanted(declared: &[(String, Vec<StyleSheetName>)]) -> BTreeMap<String, Vec<String>> {
    let mut wanted = BTreeMap::from([("base".to_owned(), Vec::new())]);
    let pairs = declared
        .iter()
        .flat_map(|(module, sheets)| sheets.iter().map(move |sheet| (module, sheet)));
    for (module, sheet) in pairs {
        let modules: &mut Vec<String> = wanted.entry(sheet.as_str().to_owned()).or_default();
        if !modules.contains(module) {
            modules.push(module.clone());
        }
    }
    wanted
}

/// The sheets libraries declare, each under the library that declares it, as `wanted` takes them.
pub(super) fn by_library(
    brought: Vec<(String, StyleSheetName)>,
) -> impl Iterator<Item = (String, Vec<StyleSheetName>)> {
    brought
        .into_iter()
        .map(|(library, sheet)| (format!("the `{library}` library"), vec![sheet]))
}

/// The problems of the sheets in `wanted`: one that cannot be found, or that does not parse.
pub(super) fn check(env: &AppEnvironment, wanted: &BTreeMap<String, Vec<String>>) -> Vec<Problem> {
    wanted
        .iter()
        .filter_map(|(sheet, modules)| check_sheet(env, sheet, modules))
        .collect()
}

/// The problem of the sheet `name`, declared by `modules`, if it has one.
fn check_sheet(env: &AppEnvironment, name: &str, modules: &[String]) -> Option<Problem> {
    let declared_by = if modules.is_empty() {
        String::new()
    } else {
        format!(", declared by {}", modules.join(", "))
    };
    let Some(asset) = assets::stylesheet(env, name) else {
        let message = format!("style sheet not found{declared_by}");
        return Some(Problem::new(Kind::Style, name, message));
    };
    let parsed = StyleSheetName::new(name)
        .and_then(|sheet| LightningCssAdapter::new().parse_stylesheet(sheet, asset.source()));
    let error = parsed.err()?;
    let message = format!("{error}{declared_by}");
    Some(
        Problem::new(Kind::Style, name, message)
            .in_file(asset.origin().path().map(Path::to_path_buf)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheets(names: &[&str]) -> Vec<StyleSheetName> {
        names
            .iter()
            .map(|name| StyleSheetName::new(*name).unwrap())
            .collect()
    }

    #[test]
    fn test_base_is_always_wanted_and_a_sheet_lists_each_declaring_module_once() {
        let declared = vec![
            ("bar".to_owned(), sheets(&["shared", "bar"])),
            ("clock".to_owned(), sheets(&["shared", "shared"])),
        ];

        let wanted = wanted(&declared);

        assert_eq!(
            wanted.into_iter().collect::<Vec<_>>(),
            [
                ("bar".to_owned(), vec!["bar".to_owned()]),
                ("base".to_owned(), vec![]),
                (
                    "shared".to_owned(),
                    vec!["bar".to_owned(), "clock".to_owned()]
                ),
            ]
        );
    }
}
