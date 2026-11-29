//! Converts Rust values to Lua values the way scripts expect them: an absent value is `nil`.
use mlua::{Lua, LuaSerdeExt, SerializeOptions, Value};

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
