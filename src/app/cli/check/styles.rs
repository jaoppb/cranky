//! The style sheets `config check` parses, and the problems with them.

use super::report::{Kind, Problem};
use crate::features::styling::adapters::lightningcss::LightningCssAdapter;
use crate::features::styling::domain::StyleSheetName;
use crate::features::styling::ports::CssParserPort;
use crate::shared::assets;
use crate::shared::env::domain::AppEnvironment;
use std::collections::BTreeMap;
use std::path::Path;

/// The sheets to check, each with the modules that declare it, by name; `base` is always there,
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

/// The problems of the sheets in `wanted`: one that cannot be found, or that does not parse.
pub(super) fn check(env: &AppEnvironment, wanted: &BTreeMap<String, Vec<String>>) -> Vec<Problem> {
    wanted
        .iter()
        .filter_map(|(sheet, modules)| check_sheet(env, sheet, modules))
        .collect()
}

/// The problem of the sheet `name`, declared by `modules`, if it has one.
fn check_sheet(env: &AppEnvironment, name: &str, modules: &[String]) -> Option<Problem> {
    let problem = |message: String| Problem::new(Kind::Style, name, message);
    let Some(asset) = assets::stylesheet(env, name) else {
        let declared_by = if modules.is_empty() {
            String::new()
        } else {
            format!(", declared by {}", modules.join(", "))
        };
        return Some(problem(format!("style sheet not found{declared_by}")));
    };
    let parsed = StyleSheetName::new(name)
        .and_then(|sheet| LightningCssAdapter::new().parse_stylesheet(sheet, asset.source()));
    let error = parsed.err()?;
    Some(problem(error.to_string()).in_file(asset.origin().path().map(Path::to_path_buf)))
}
