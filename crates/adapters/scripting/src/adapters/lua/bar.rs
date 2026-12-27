//! The `surface` global of a Lua module, the surface the module sits in as a plain table, and
//! `bar`, its deprecated spelling.
use cranky_module_runtime::ports::BarView;
use cranky_primitives::Edge;
use mlua::Lua;

/// Replaces the `surface` and `bar` globals with tables describing `bar`.
///
/// `surface` holds `name`, `anchor`, `orientation` and the `width` and `height` it has on screen,
/// `nil` while unknown. `bar` holds `name`, `edge` (`nil` at the centre), `orientation` and
/// `size`.
///
/// # Errors
///
/// Returns `mlua::Error` if a table cannot be built or set.
pub(super) fn set_bar(lua: &Lua, bar: &BarView) -> mlua::Result<()> {
    lua.globals().set("surface", surface_table(lua, bar)?)?;
    let table = lua.create_table()?;
    table.set("name", bar.name().as_str())?;
    table.set("edge", bar.edge().map(Edge::as_str))?;
    table.set("orientation", bar.orientation().as_str())?;
    table.set("size", bar.size())?;
    lua.globals().set("bar", table)
}

/// The `surface` table of `bar`.
fn surface_table(lua: &Lua, bar: &BarView) -> mlua::Result<mlua::Table> {
    let table = lua.create_table()?;
    table.set("name", bar.name().as_str())?;
    table.set("anchor", bar.anchor().as_str())?;
    table.set("orientation", bar.orientation().as_str())?;
    table.set("width", bar.on_screen().width())?;
    table.set("height", bar.on_screen().height())?;
    Ok(table)
}
