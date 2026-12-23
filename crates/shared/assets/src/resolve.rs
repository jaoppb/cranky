//! The lookup order itself: user directory, assets directory, then the binary.

use super::{Asset, AssetOrigin};
use cranky_embedded::{libs, modules, styles};
use cranky_env::domain::AppEnvironment;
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

/// How the places and the engines of a module combine into one order of candidate scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptOrder {
    /// Each place with all its engines before the next place.
    LayerFirst,
    /// Each engine in all its places before the next engine.
    EngineFirst,
}

/// The extensions to look for, best engine first, and how they combine with the places.
#[derive(Debug, Clone, Copy)]
pub struct Candidates<'ext> {
    extensions: &'ext [&'ext str],
    order: ScriptOrder,
}

impl<'ext> Candidates<'ext> {
    /// The scripts with one of `extensions`, `extensions` being in the order of the engines'
    /// preference, ordered as `order` says.
    #[must_use]
    pub const fn new(extensions: &'ext [&'ext str], order: ScriptOrder) -> Self {
        Self { extensions, order }
    }

    /// The (place, extension) pairs, best first.
    fn pairs(self) -> Vec<(Layer, &'ext str)> {
        let extensions = self.extensions.iter().copied();
        match self.order {
            ScriptOrder::LayerFirst => LAYERS
                .into_iter()
                .flat_map(|layer| extensions.clone().map(move |extension| (layer, extension)))
                .collect(),
            ScriptOrder::EngineFirst => extensions
                .flat_map(|extension| LAYERS.into_iter().map(move |layer| (layer, extension)))
                .collect(),
        }
    }
}

/// Every script of module `name` that exists with one of the extensions of `candidates`, best
/// first.
///
/// The order is the one `candidates` names: every extension of a place before the next place, or
/// every place of an extension before the next extension. The reads are lazy, so a caller that
/// stops at the first script that loads reads nothing further.
pub fn module_scripts<'ext>(
    env: &'ext AppEnvironment,
    name: &'ext str,
    candidates: Candidates<'ext>,
) -> impl Iterator<Item = ModuleScript<'ext>> {
    candidates
        .pairs()
        .into_iter()
        .filter_map(move |(layer, extension)| script_in(layer, env, (name, extension)))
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

/// The library `<name>.<extension>` from the first place that has it.
#[must_use]
pub fn library(env: &AppEnvironment, name: &str, extension: &str) -> Option<Asset> {
    LAYERS
        .into_iter()
        .find_map(|layer| library_in(layer, env, (name, extension)))
}

/// The builtin library `(name, extension)`: the copy the bar runs when the user has not
/// overridden it, from the assets directory or else the binary.
#[must_use]
pub fn builtin_library(env: &AppEnvironment, name: &str, extension: &str) -> Option<Asset> {
    [Layer::AssetsDir, Layer::Embedded]
        .into_iter()
        .find_map(|layer| library_in(layer, env, (name, extension)))
}

/// The library `(name, extension)` in `layer`, if it has one.
fn library_in(
    layer: Layer,
    env: &AppEnvironment,
    (name, extension): (&str, &str),
) -> Option<Asset> {
    let file = format!("{name}.{extension}");
    match layer {
        Layer::User => read(&env.config_dir().lib_dir(), &file, AssetOrigin::User),
        Layer::AssetsDir => read(&env.assets_dir()?.lib_dir(), &file, AssetOrigin::AssetsDir),
        Layer::Embedded => libs::source(name, extension).map(embedded),
    }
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
