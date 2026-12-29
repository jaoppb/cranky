//! Helpers the `sys.store` tests share: a module of either engine on a given store.
use super::LuaEngineAdapter;
use super::RhaiEngineAdapter;
use crate::adapters::shared::library::NoLibraries;
use crate::ports::ScriptEnginePort;
use cranky_config::domain::Config;
use cranky_config::domain::ModuleConfig;
use cranky_module_runtime::ports::AnyModulePort;
use cranky_module_runtime::ports::ModuleInitError;
use cranky_module_runtime::ports::ScriptArgs;
use cranky_module_runtime::ports::ScriptCtx;
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::FunctionName;
use cranky_primitives::ModuleOptions;
use cranky_store::domain::OwnerName;
use cranky_store::domain::Value;
use cranky_store::ports::OwnerStore;
use cranky_store::ports::Store;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub(super) enum Language {
    Lua,
    Rhai,
}

pub(super) const BOTH: [Language; 2] = [Language::Lua, Language::Rhai];

/// A script of a Lua and of a Rhai module with the same behavior.
pub(super) struct Case {
    pub(super) lua: &'static str,
    pub(super) rhai: &'static str,
}

impl Case {
    pub(super) const fn source(&self, language: Language) -> &'static str {
        match language {
            Language::Lua => self.lua,
            Language::Rhai => self.rhai,
        }
    }
}

pub(super) fn loaded(
    language: Language,
    store: Arc<dyn Store>,
    (name, source): (&str, &str),
) -> Box<dyn AnyModulePort> {
    let libraries = Arc::new(NoLibraries);
    let engine: Box<dyn ScriptEnginePort> = match language {
        Language::Lua => Box::new(LuaEngineAdapter::new(libraries, store)),
        Language::Rhai => Box::new(RhaiEngineAdapter::new(libraries, store)),
    };
    engine
        .load_module(name, source)
        .unwrap_or_else(|error| panic!("{language:?}: {error}"))
}

pub(super) fn init(module: &mut dyn AnyModulePort) -> Result<(), ModuleInitError> {
    let config = ModuleConfig::new("case".into(), ModuleOptions::default());
    module.init_in_main_bar(&config, &Config::default())
}

/// The module `name` of `source` on `store`, after its `init` ran without error.
pub(super) fn run(
    language: Language,
    store: Arc<dyn Store>,
    (name, source): (&str, &str),
) -> Box<dyn AnyModulePort> {
    let mut module = loaded(language, store, (name, source));
    init(module.as_mut()).unwrap_or_else(|error| panic!("{language:?}: {error}"));
    module
}

pub(super) fn owner(store: &dyn Store, name: &str) -> Arc<dyn OwnerStore> {
    store.open(&OwnerName::parse(name).unwrap_or_else(|error| panic!("{error}")))
}

pub(super) fn text(value: &str) -> Value {
    Value::Text(value.to_string())
}

pub(super) fn map<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Map(BTreeMap::from(
        entries.map(|(key, value)| (key.to_string(), value)),
    ))
}

/// Fails unless the text saved under `label` holds `expected`.
pub(super) fn assert_message(
    saved: &dyn OwnerStore,
    (label, expected): (&str, &str),
    language: Language,
) {
    let Some(Value::Text(message)) = saved.get(label) else {
        panic!("{language:?}: nothing saved under {label}");
    };
    assert!(
        message.contains(expected),
        "{language:?} {label}: {message}"
    );
}

pub(super) fn click(module: &mut dyn AnyModulePort) -> Result<(), ModuleInitError> {
    let args = ScriptArgs::new(ScriptCtx::click(None), &[]);
    module.call_function_with_args(&FunctionName::new("click"), &args)
}
