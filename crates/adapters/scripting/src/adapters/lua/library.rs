//! `require` of a cranky library in a Lua script.
use super::metadata::declared_styles;
use crate::adapters::shared::library::Libraries;
use mlua::{Function, Lua};

/// Where the searcher goes in `package.searchers`: after the preload table, before Lua's own
/// searchers of the file system.
const SEARCHER_INDEX: i64 = 2;

/// The loader `require` calls: runs the library's chunk, then reads what it declares, so that a
/// library it requires has declared first. Written in Lua so that errors pass through unchanged.
const LOADER: &str = "local chunk, declare = ...
return function(...)
    local library = chunk(...)
    declare(library)
    return library
end";

/// Makes `require` of `lua` look in `libraries` first.
///
/// # Errors
///
/// Returns `mlua::Error` if `package.searchers` is missing or cannot be changed.
pub(super) fn register_libraries(lua: &Lua, libraries: &Libraries) -> mlua::Result<()> {
    let searchers = lua
        .globals()
        .get::<mlua::Table>("package")?
        .get::<mlua::Table>("searchers")?;
    let libraries = libraries.clone();
    let searcher = lua.create_function(move |lua, name: String| search(lua, &libraries, &name))?;
    searchers.raw_insert(SEARCHER_INDEX, searcher)
}

/// What a searcher returns for `name`: the chunk that loads the library, or the line `require`
/// adds to its error.
fn search(lua: &Lua, libraries: &Libraries, name: &str) -> mlua::Result<mlua::Value> {
    let Some(source) = libraries.source_of(name) else {
        let missing = lua.create_string(format!("\n\tno cranky library '{name}'"))?;
        return Ok(mlua::Value::String(missing));
    };
    let chunk_name = format!("@lib/{name}.{}", libraries.extension());
    let chunk = lua.load(source).set_name(chunk_name).into_function()?;
    loader(lua, chunk, (libraries, name)).map(mlua::Value::Function)
}

/// [`LOADER`] for `chunk`, the library `name` of `libraries`.
fn loader(
    lua: &Lua,
    chunk: Function,
    (libraries, name): (&Libraries, &str),
) -> mlua::Result<Function> {
    let (libraries, name) = (libraries.clone(), name.to_owned());
    let declare = lua.create_function(move |_, library: mlua::Value| {
        if let mlua::Value::Table(table) = library {
            libraries.declare(&name, &declared_styles(&table));
        }
        Ok(())
    })?;
    lua.load(LOADER)
        .set_name("=library loader")
        .into_function()?
        .call((chunk, declare))
}
