//! Which modules and style sheets exist, and which copy of one wins.

use super::{Asset, module_scripts};
use crate::shared::embedded::{modules, styles};
use crate::shared::env::domain::AppEnvironment;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;

/// The extensions of module scripts, in the order the loader tries the engines: Lua, then Rhai.
pub const MODULE_EXTENSIONS: [&str; 2] = ["lua", "rhai"];

/// Every module name any of the three places holds a script for, sorted.
#[must_use]
pub fn module_names(env: &AppEnvironment) -> BTreeSet<String> {
    let embedded = modules::file_names().map(OsString::from);
    let user = file_names_in(&env.config_dir().modules_dir());
    let assets = env
        .assets_dir()
        .map(|dir| file_names_in(&dir.widgets_dir()));
    embedded
        .chain(user)
        .chain(assets.into_iter().flatten())
        .filter_map(|file| stem_with(&file, &MODULE_EXTENSIONS))
        .collect()
}

/// Every style sheet name any of the three places holds, sorted.
#[must_use]
pub fn style_names(env: &AppEnvironment) -> BTreeSet<String> {
    let embedded = styles::names().map(str::to_owned);
    let user = file_names_in(&env.config_dir().styles_dir());
    let assets = env.assets_dir().map(|dir| file_names_in(&dir.styles_dir()));
    let files = user.chain(assets.into_iter().flatten());
    files
        .filter_map(|file| stem_with(&file, &["css"]))
        .chain(embedded)
        .collect()
}

/// The script of module `name` the bar loads when no engine is pinned: the first one of
/// [`module_scripts`] over [`MODULE_EXTENSIONS`], with its extension.
#[must_use]
pub fn module_script(env: &AppEnvironment, name: &str) -> Option<(String, Asset)> {
    let script = module_scripts(env, name, &MODULE_EXTENSIONS).next()?;
    Some((script.extension().to_owned(), script.asset().clone()))
}

/// The names of the entries of `dir`; none when it cannot be read.
fn file_names_in(dir: &Path) -> impl Iterator<Item = OsString> + use<> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.file_name()))
}

/// The part of `file` before its extension, when that is one of `extensions`.
fn stem_with(file: &std::ffi::OsStr, extensions: &[&str]) -> Option<String> {
    let path = Path::new(file);
    if !extensions.contains(&path.extension()?.to_str()?) {
        return None;
    }
    Some(path.file_stem()?.to_str()?.to_owned())
}

#[cfg(test)]
mod tests;
