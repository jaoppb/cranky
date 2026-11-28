//! The lookup order itself: user directory, assets directory, then the binary.

use super::{Asset, AssetOrigin};
use crate::shared::embedded::{modules, styles};
use crate::shared::env::domain::AppEnvironment;
use std::path::{Path, PathBuf};

/// One of the three places an asset can come from, highest priority first.
#[derive(Debug, Clone, Copy)]
enum Layer {
    User,
    AssetsDir,
    Embedded,
}

const LAYERS: [Layer; 3] = [Layer::User, Layer::AssetsDir, Layer::Embedded];

/// A module script found for one of the extensions asked for.
#[derive(Debug)]
pub struct ModuleScript<'ext> {
    extension: &'ext str,
    asset: Asset,
}

impl<'ext> ModuleScript<'ext> {
    /// The extension of the script, one of those passed to [`module_scripts`].
    #[must_use]
    pub const fn extension(&self) -> &'ext str {
        self.extension
    }

    /// The script and where it came from.
    #[must_use]
    pub const fn asset(&self) -> &Asset {
        &self.asset
    }
}

/// Every script of module `name` that exists with one of `extensions`, best first.
///
/// All of a place's extensions, in the order given, come before the next place. The reads are lazy, so a
/// caller that stops at the first script that loads reads nothing further.
pub fn module_scripts<'ext>(
    env: &'ext AppEnvironment,
    name: &'ext str,
    extensions: &'ext [&'ext str],
) -> impl Iterator<Item = ModuleScript<'ext>> {
    LAYERS.into_iter().flat_map(move |layer| {
        extensions
            .iter()
            .filter_map(move |extension| script_in(layer, env, (name, extension)))
    })
}

/// The style sheet `name` from the first place that has it.
#[must_use]
pub fn stylesheet(env: &AppEnvironment, name: &str) -> Option<Asset> {
    LAYERS
        .into_iter()
        .find_map(|layer| style_in(layer, env, name))
}

/// The builtin script `(name, extension)`: the copy the bar runs when the user has not
/// overridden it, from the assets directory or else the binary.
#[must_use]
pub fn builtin_script(env: &AppEnvironment, name: &str, extension: &str) -> Option<Asset> {
    [Layer::AssetsDir, Layer::Embedded]
        .into_iter()
        .find_map(|layer| script_in(layer, env, (name, extension)))
        .map(|script| script.asset)
}

/// The builtin style sheet `name`: the copy the bar runs when the user has not overridden it,
/// from the assets directory or else the binary.
#[must_use]
pub fn builtin_stylesheet(env: &AppEnvironment, name: &str) -> Option<Asset> {
    [Layer::AssetsDir, Layer::Embedded]
        .into_iter()
        .find_map(|layer| style_in(layer, env, name))
}

/// The script `(name, extension)` in `layer`, if it has one.
fn script_in<'ext>(
    layer: Layer,
    env: &AppEnvironment,
    (name, extension): (&str, &'ext str),
) -> Option<ModuleScript<'ext>> {
    let file = format!("{name}.{extension}");
    let asset = match layer {
        Layer::User => read(&env.config_dir().modules_dir(), &file, AssetOrigin::User),
        Layer::AssetsDir => read(
            &env.assets_dir()?.widgets_dir(),
            &file,
            AssetOrigin::AssetsDir,
        ),
        Layer::Embedded => modules::source(name, extension).map(embedded),
    }?;
    Some(ModuleScript { extension, asset })
}

/// The style sheet `name` in `layer`, if it has one.
fn style_in(layer: Layer, env: &AppEnvironment, name: &str) -> Option<Asset> {
    let file = format!("{name}.css");
    match layer {
        Layer::User => read(&env.config_dir().styles_dir(), &file, AssetOrigin::User),
        Layer::AssetsDir => read(
            &env.assets_dir()?.styles_dir(),
            &file,
            AssetOrigin::AssetsDir,
        ),
        Layer::Embedded => styles::source(name).map(embedded),
    }
}

/// The file `file` in `dir`, if it can be read, tagged by `origin` with its path.
fn read(dir: &Path, file: &str, origin: fn(PathBuf) -> AssetOrigin) -> Option<Asset> {
    let path = dir.join(file);
    let source = std::fs::read_to_string(&path).ok()?;
    Some(Asset::new(origin(path), source))
}

/// The binary's copy `text`, as an asset.
fn embedded(text: &str) -> Asset {
    Asset::new(AssetOrigin::Embedded, text.to_owned())
}
