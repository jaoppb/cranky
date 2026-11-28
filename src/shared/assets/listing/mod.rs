//! Which modules and style sheets exist, and which copy of one wins.

use crate::shared::embedded::{modules, styles};
use crate::shared::env::domain::AppEnvironment;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;

/// Every module name any of the three places holds a script with one of `extensions` for,
/// sorted.
#[must_use]
pub fn module_names(env: &AppEnvironment, extensions: &[&str]) -> BTreeSet<String> {
    let embedded = modules::file_names().map(OsString::from);
    let user = file_names_in(&env.config_dir().modules_dir());
    let assets = env
        .assets_dir()
        .map(|dir| file_names_in(&dir.widgets_dir()));
    embedded
        .chain(user)
        .chain(assets.into_iter().flatten())
        .filter_map(|file| stem_with(&file, extensions))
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

/// Every module name the binary or the assets directory holds a script with one of `extensions`
/// for, sorted: the modules that can be ejected, since the user's own files are not builtins.
#[must_use]
pub fn builtin_module_names(env: &AppEnvironment, extensions: &[&str]) -> BTreeSet<String> {
    let embedded = modules::file_names().map(OsString::from);
    let assets = env
        .assets_dir()
        .map(|dir| file_names_in(&dir.widgets_dir()));
    embedded
        .chain(assets.into_iter().flatten())
        .filter_map(|file| stem_with(&file, extensions))
        .collect()
}

/// Every style sheet name the binary or the assets directory holds, sorted.
#[must_use]
pub fn builtin_style_names(env: &AppEnvironment) -> BTreeSet<String> {
    let assets = env.assets_dir().map(|dir| file_names_in(&dir.styles_dir()));
    assets
        .into_iter()
        .flatten()
        .filter_map(|file| stem_with(&file, &["css"]))
        .chain(styles::names().map(str::to_owned))
        .collect()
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
