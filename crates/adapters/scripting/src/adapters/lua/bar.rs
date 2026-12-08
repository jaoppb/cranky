//! The `bar` global of a Lua module: the bar the module sits in, as a plain table.
use cranky_module_runtime::ports::BarView;
use mlua::Lua;

/// Replaces the `bar` global with a table describing `bar`: its `name`, `edge`, `orientation` and
/// `size`.
///
/// # Errors
///
/// Returns `mlua::Error` if the table cannot be built or set.
pub(super) fn set_bar(lua: &Lua, bar: &BarView) -> mlua::Result<()> {
    let table = lua.create_table()?;
    table.set("name", bar.name().as_str())?;
    table.set("edge", bar.edge().as_str())?;
    table.set("orientation", bar.orientation().as_str())?;
    table.set("size", bar.size())?;
    lua.globals().set("bar", table)
}
