//! The library's way to what the bar runs a module with: its script, found and loaded as the
//! registry does, and the style resolver of its sheets.

use super::{BuiltinError, BuiltinModules};
use cranky_config::domain::{EngineSelection, ResolutionConfig};
use cranky_env::domain::AppEnvironment;
use cranky_module_runtime::ports::AnyModulePort;
use cranky_primitives::ModuleName;
use cranky_render::styling::adapters::fs_loader::{CompositeStyleResolver, FsStyleLoader};
use cranky_render::styling::adapters::lightningcss::LightningCssAdapter;
use cranky_render::styling::domain::StyleSheetName;
use cranky_render::styling::ports::{
    CssParserPort, ParsedStyleSheetPort, StyleLoaderPort, StyleResolverPort,
};
use cranky_store::adapters::MemoryStore;
use std::sync::Arc;

/// Loads the module `name` in the engine `engine` names, looking where the bar looks under
/// `app_env` with the default `[resolution]`.
///
/// The module is not yet initialised, and what it saves with `sys.store` stays in memory.
///
/// # Errors
///
/// Returns [`BuiltinError::UnsupportedEngine`] if the explicit engine is unknown, or
/// [`BuiltinError::ModuleNotFound`] if no script of that name and engine loads.
pub fn load_module(
    name: &ModuleName,
    engine: &EngineSelection,
    app_env: &AppEnvironment,
) -> Result<Box<dyn AnyModulePort>, BuiltinError> {
    let resolution = ResolutionConfig::default();
    let store = Arc::new(MemoryStore::default());
    BuiltinModules::find_module_resolved(name, engine, (app_env, &resolution, store))
}

/// The style resolver a module that declares `styles` is styled with under `app_env`: `base.css`
/// first, then each sheet in order, a sheet that is missing or does not parse left out.
#[must_use]
pub fn style_resolver(
    styles: &[StyleSheetName],
    app_env: &Arc<AppEnvironment>,
) -> Arc<dyn StyleResolverPort> {
    Arc::new(CompositeStyleResolver::new(parsed_sheets(styles, app_env)))
}

/// The sheets of [`style_resolver`], for the registry to check before it resolves with them.
pub(in crate::app) fn parsed_sheets(
    styles: &[StyleSheetName],
    app_env: &Arc<AppEnvironment>,
) -> Vec<Box<dyn ParsedStyleSheetPort>> {
    let loader = FsStyleLoader::new(Arc::clone(app_env));
    let parser = LightningCssAdapter::new();
    let base = StyleSheetName::new("base").ok();
    let module_sheets = styles.iter().filter(|name| name.as_str() != "base");
    base.iter()
        .chain(module_sheets)
        .filter_map(|name| load_parsed_sheet(&loader, &parser, name))
        .collect()
}

/// The sheet `name`, read by `loader` and parsed by `parser`, or `None` if either step fails.
fn load_parsed_sheet(
    loader: &FsStyleLoader,
    parser: &LightningCssAdapter,
    name: &StyleSheetName,
) -> Option<Box<dyn ParsedStyleSheetPort>> {
    let css = loader.load_stylesheet(name).ok()?;
    parser.parse_stylesheet(name.clone(), &css).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_config::domain::EngineId;
    use cranky_render::styling::domain::{
        ClassName, ComputedStyle, ElementIdentity, ElementQuery, InheritedStyle,
    };
    use cranky_test_utils::TestHome;

    fn explicit(engine: &str) -> EngineSelection {
        EngineSelection::Explicit(EngineId::new(engine))
    }

    #[test]
    fn every_embedded_module_loads_in_both_engines_from_an_empty_home() {
        let home = TestHome::new("entry");
        for file_name in cranky_embedded::modules::file_names() {
            let (name, engine) = file_name.split_once('.').expect("an extension");
            let loaded = load_module(&ModuleName::new(name), &explicit(engine), &home);
            assert!(loaded.is_ok(), "{file_name}");
        }
        assert!(home.is_empty());
    }

    #[test]
    fn an_unknown_module_and_an_unknown_engine_are_errors() {
        let home = TestHome::new("entry");
        let missing = load_module(&ModuleName::new("nonexistent"), &explicit("lua"), &home);
        assert!(matches!(missing, Err(BuiltinError::ModuleNotFound { .. })));
        let engine = load_module(&ModuleName::new("clock"), &explicit("python"), &home);
        assert!(matches!(
            engine,
            Err(BuiltinError::UnsupportedEngine { .. })
        ));
    }

    /// The style of a `text` element of `class` resolved with the sheets of `styles`.
    fn style_of(styles: &[&str], class: &str) -> ComputedStyle {
        let home = TestHome::new("entry");
        let env = Arc::new((*home).clone());
        let names: Vec<_> = styles
            .iter()
            .map(|name| StyleSheetName::new(*name).expect("a sheet name"))
            .collect();
        let classes = [ClassName::new(class).expect("a class name")];
        let query = ElementQuery::new(ElementIdentity::new("text", None, &classes), &[], None);
        style_resolver(&names, &env)
            .resolve_style(&query, &InheritedStyle::default())
            .0
    }

    #[test]
    fn the_resolver_applies_base_css() {
        assert_ne!(style_of(&[], "tooltip"), style_of(&[], "unstyled"));
    }

    #[test]
    fn the_resolver_applies_the_modules_sheet_on_top_of_base_css() {
        assert_ne!(style_of(&["clock"], "calendar"), style_of(&[], "calendar"));
    }
}
