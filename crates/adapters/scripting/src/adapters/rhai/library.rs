//! `import` of a cranky library in a Rhai script.
use super::metadata::declared_styles;
use crate::adapters::shared::library::Libraries;
use rhai::module_resolvers::{FileModuleResolver, ModuleResolversCollection};
use rhai::{Engine, EvalAltResult, Module, ModuleResolver, Position, Scope, Shared};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard};

/// The modules already built and the names being built.
#[derive(Default)]
struct Loaded {
    built: BTreeMap<String, Shared<Module>>,
    building: BTreeSet<String>,
}

/// Resolves `import` against the libraries of one module's engine, building each one once.
struct LibraryResolver {
    libraries: Libraries,
    loaded: Mutex<Loaded>,
}

/// Makes `import` of `engine` look in `libraries` first, then in the files it looked in before.
pub(super) fn install_libraries(engine: &mut Engine, libraries: &Libraries) {
    let mut resolvers = ModuleResolversCollection::new();
    resolvers.push(LibraryResolver {
        libraries: libraries.clone(),
        loaded: Mutex::default(),
    });
    resolvers.push(FileModuleResolver::new());
    engine.set_module_resolver(resolvers);
}

impl LibraryResolver {
    /// The record, even when a holder panicked.
    fn locked(&self) -> MutexGuard<'_, Loaded> {
        self.loaded
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Compiles and runs `source` as the module of the library `name`.
    fn build(
        &self,
        engine: &Engine,
        (name, source): (&str, &str),
    ) -> Result<Shared<Module>, Box<EvalAltResult>> {
        let mut ast = engine
            .compile(source)
            .map_err(|error| format!("lib/{name}.{}: {error}", self.libraries.extension()))?;
        ast.set_source(format!("lib/{name}.{}", self.libraries.extension()));
        let module = Module::eval_ast_as_new(Scope::new(), &ast, engine)?;
        // After the module ran, so that a library it imports has declared first.
        self.libraries.declare(name, &declared_styles(engine, &ast));
        Ok(module.into())
    }

    /// Builds the library `name`, which [`start_building`](Self::start_building) recorded, and
    /// keeps it when that worked.
    fn build_and_keep(
        &self,
        engine: &Engine,
        (name, source): (&str, &str),
    ) -> Result<Shared<Module>, Box<EvalAltResult>> {
        let built = self.build(engine, (name, source));
        let mut loaded = self.locked();
        loaded.building.remove(name);
        if let Ok(module) = &built {
            loaded.built.insert(name.to_owned(), module.clone());
        }
        built
    }

    /// Records `name` as being built, failing when it already is: an import that goes round in a
    /// circle would otherwise overflow the stack.
    fn start_building(&self, name: &str, position: Position) -> Result<(), Box<EvalAltResult>> {
        if self.locked().building.insert(name.to_owned()) {
            return Ok(());
        }
        let message = format!("library '{name}' imports itself, directly or through another");
        Err(EvalAltResult::ErrorRuntime(message.into(), position).into())
    }
}

impl ModuleResolver for LibraryResolver {
    fn resolve(
        &self,
        engine: &Engine,
        _source: Option<&str>,
        path: &str,
        pos: Position,
    ) -> Result<Shared<Module>, Box<EvalAltResult>> {
        if let Some(module) = self.locked().built.get(path) {
            return Ok(module.clone());
        }
        let Some(source) = self.libraries.source_of(path) else {
            return Err(EvalAltResult::ErrorModuleNotFound(path.to_owned(), pos).into());
        };
        let built = self
            .start_building(path, pos)
            .and_then(|()| self.build_and_keep(engine, (path, &source)));
        // A resolver may only fail with these two errors; the collection panics on any other.
        built.map_err(|error| EvalAltResult::ErrorInModule(path.to_owned(), error, pos).into())
    }
}
