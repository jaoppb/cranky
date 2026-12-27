//! Moves values across the Lua boundary.
//!
//! The userdata wrappers carry `VNode`s, popups, panels and monitor info, and Rust values become the
//! Lua values scripts expect, where an absent value is `nil`.
use cranky_primitives::geometry::Size;
use cranky_primitives::{ScriptMonitorInfo, ScriptWorkspaceId};
use cranky_render::vdom::domain::{PanelSpec, PopupSpec, VNode};
use mlua::serde::SerializeOptions;
use mlua::{IntoLua, Lua, LuaSerdeExt, UserData, UserDataFields, UserDataMethods, Value};

#[derive(Clone)]
pub(crate) struct LuaVNode(pub VNode);

impl UserData for LuaVNode {}

#[derive(Clone)]
pub(super) struct LuaPopup(pub PopupSpec);

impl UserData for LuaPopup {}

#[derive(Clone)]
pub(super) struct LuaPanel(pub PanelSpec);

impl UserData for LuaPanel {}

#[derive(Clone)]
pub(crate) struct LuaMonitor(pub ScriptMonitorInfo);

impl UserData for LuaMonitor {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("id", |_, this| Ok(this.0.id().as_str().to_string()));
        fields.add_field_method_get("name", |_, this| Ok(this.0.display_name()));
        fields.add_field_method_get("width", |_, this| {
            Ok(this.0.size().as_ref().map(Size::width))
        });
        fields.add_field_method_get("height", |_, this| {
            Ok(this.0.size().as_ref().map(Size::height))
        });
        fields.add_field_method_get("scale", |_, this| Ok(this.0.scale().value()));
        fields.add_field_method_get("is_focused", |_, this| Ok(this.0.is_focused()));
        fields.add_field_method_get("active_workspace_id", |_, this| {
            Ok(this.0.active_workspace_id())
        });
        fields.add_field_method_get("special_workspace_id", |lua, this| {
            match this.0.special_workspace_id() {
                Some(ScriptWorkspaceId::Number(number)) => number.into_lua(lua),
                Some(ScriptWorkspaceId::Name(name)) => name.as_str().into_lua(lua),
                None => Ok(mlua::Value::Nil),
            }
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(mlua::MetaMethod::ToString, |_, this, ()| {
            Ok(this.0.id().as_str().to_string())
        });
    }
}

/// `value` as a Lua value, with `Option::None` and the unit value as `nil` instead of mlua's
/// `Value::NULL` userdata, which is truthy and so defeats a script's `value or fallback`.
///
/// # Errors
///
/// Returns `mlua::Error` if `value` does not serialize.
pub(super) fn to_lua(lua: &Lua, value: &impl serde::Serialize) -> mlua::Result<Value> {
    let options = SerializeOptions::new()
        .serialize_none_to_null(false)
        .serialize_unit_to_null(false);
    lua.to_value_with(value, options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Serialize)]
    struct Sample {
        absent: Option<String>,
        present: Option<String>,
        unit: (),
    }

    #[test]
    fn test_to_lua_encodes_none_and_unit_as_nil() {
        let lua = Lua::new();
        let value = to_lua(
            &lua,
            &Sample {
                absent: None,
                present: Some("kept".into()),
                unit: (),
            },
        )
        .unwrap();
        lua.globals().set("sample", value).unwrap();
        let summary: String = lua
            .load(
                r#"return tostring(sample.absent == nil) .. "|" .. (sample.absent or "fallback")
                    .. "|" .. sample.present .. "|" .. tostring(sample.unit == nil)"#,
            )
            .eval()
            .unwrap();
        assert_eq!(summary, "true|fallback|kept|true");
    }
}
