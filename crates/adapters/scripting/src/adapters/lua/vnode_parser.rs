//! Turns the tables a Lua `render()` returns into a `VNode` tree.
//!
//! It reads the node kinds, the fields particular to a progress bar or an embedded module, and the
//! popup a table describes.
use super::convert::{LuaPopup, LuaVNode};
use super::parser_props::{
    parse_common_props, parse_image_data_and_size, parse_module_options, parse_text_content,
    parse_ui_action,
};
use cranky_primitives::numeric::f64_to_f32;
use cranky_primitives::{ModuleInstanceId, ModuleName};
use cranky_render::styling::domain::{Orientation, ProgressValue};
use cranky_render::vdom::domain::{
    AnchorDirection, ImageContent, ModuleParams, PopupOffset, PopupSpec, ProgressBar, SliderParams,
    SliderSpec, TextContent, VNode,
};
use mlua::{Lua, LuaSerdeExt};

pub(super) fn parse_table_children(lua: &Lua, table: &mlua::Table) -> mlua::Result<Vec<VNode>> {
    let mut children_vec = Vec::new();
    if let Ok(children) = table.get::<mlua::Table>("children") {
        for pair in children.sequence_values::<mlua::Value>() {
            let child_val = pair?;
            children_vec.push(value_to_vnode(lua, child_val)?);
        }
    }
    Ok(children_vec)
}

fn table_to_vnode(lua: &Lua, table: mlua::Table) -> mlua::Result<VNode> {
    let typ: String = table.get::<Option<String>>("type")?.unwrap_or_default();
    let (selectors, interactions, attachments) = parse_common_props(lua, &table)?;

    let node = match typ.as_str() {
        "flex" => VNode::new_flex(parse_table_children(lua, &table)?, selectors, interactions),
        "grid" => VNode::new_grid(parse_table_children(lua, &table)?, selectors, interactions),
        "text" => {
            let text_str = parse_text_content(&table)?;
            VNode::new_text(TextContent::new(text_str), selectors, interactions)
        }
        "progress" => VNode::new_progress(parse_progress_bar(&table)?, selectors, interactions),
        "slider" => VNode::new_progress(parse_slider_bar(lua, &table)?, selectors, interactions),
        "rect" => VNode::new_rect(selectors, interactions),
        "image" => {
            let (data, pixel_size) = parse_image_data_and_size(lua, &table)?;
            let image = ImageContent::new(data, pixel_size);
            VNode::new_image(image, selectors, interactions.into_tooltip())
        }
        "module" => VNode::new_module(parse_module_params(lua, &table)?, selectors, interactions),
        _ => return lua.from_value::<VNode>(mlua::Value::Table(table)),
    };

    Ok(attachments.attach_to(node))
}

/// Converts a Lua value (either `LuaVNode` `UserData` or a table) into a `VNode`.
///
/// # Errors
///
/// Returns `mlua::Error` if value conversion fails.
pub(crate) fn value_to_vnode(lua: &Lua, val: mlua::Value) -> mlua::Result<VNode> {
    match val {
        mlua::Value::UserData(user_data) => {
            if let Ok(lua_vnode) = user_data.borrow::<LuaVNode>() {
                return Ok(lua_vnode.0.clone());
            }
            Err(mlua::Error::FromLuaConversionError {
                from: "UserData",
                to: "VNode".to_string(),
                message: Some("UserData is not a LuaVNode".to_string()),
            })
        }
        mlua::Value::Table(table) => table_to_vnode(lua, table),
        other => lua.from_value::<VNode>(other),
    }
}

/// The `orientation` of `table`: horizontal when unset, and for a name that is not one.
fn parse_orientation(table: &mlua::Table) -> mlua::Result<Orientation> {
    Ok(table
        .get::<Option<String>>("orientation")?
        .map_or_else(Orientation::default, |name| {
            Orientation::parse_lenient(&name)
        }))
}

/// The progress bar `table` describes: its `value`, empty when unset, along its `orientation`.
pub(super) fn parse_progress_bar(table: &mlua::Table) -> mlua::Result<ProgressBar> {
    let value_num = table.get::<Option<f32>>("value")?.unwrap_or(0.0);
    let orientation = parse_orientation(table)?;
    Ok(ProgressBar::new(
        ProgressValue::new(value_num).unwrap_or_default(),
        orientation,
    ))
}

/// The slider `table` describes: its `value`, `min`, `max`, `step`, `orientation` and `on_change`.
/// A value that is not a number counts as NaN, which falls back like a bad range does.
pub(super) fn parse_slider_bar(lua: &Lua, table: &mlua::Table) -> mlua::Result<ProgressBar> {
    let orientation = parse_orientation(table)?;
    let params = SliderParams {
        value: number_or_nan(table.get("value")?),
        min: number_or_nan(table.get("min")?),
        max: number_or_nan(table.get("max")?),
        step: number_or_nan(table.get("step")?),
        on_change: parse_ui_action(lua, table.get("on_change")?),
    };
    let (fraction, spec) = SliderSpec::from_script(params);
    Ok(ProgressBar::new(fraction, orientation).into_slider(spec))
}

/// The number `value` holds: none when it is nil, NaN when it is anything but a number.
fn number_or_nan(value: Option<mlua::Value>) -> Option<f32> {
    match value? {
        mlua::Value::Nil => None,
        mlua::Value::Number(number) => Some(f64_to_f32(number)),
        mlua::Value::Integer(integer) => Some(f64_to_f32(
            i32::try_from(integer).map_or(f64::NAN, f64::from),
        )),
        _ => Some(f32::NAN),
    }
}

/// The module `table` embeds: its `name`, which it must have, its `instance_id` and `options`.
pub(super) fn parse_module_params(lua: &Lua, table: &mlua::Table) -> mlua::Result<ModuleParams> {
    let name_str = table.get::<String>("name")?;
    let instance_id_str = table.get::<Option<String>>("instance_id")?;
    let options = parse_module_options(lua, table)?;
    Ok(ModuleParams::new(
        ModuleName::new(name_str),
        instance_id_str.map(ModuleInstanceId::new),
        options,
    ))
}

fn parse_offset(table: &mlua::Table) -> Option<PopupOffset> {
    table.get::<mlua::Table>("offset").ok().map(|offset_table| {
        let dx = offset_table
            .get::<Option<i32>>("x")
            .ok()
            .flatten()
            .or_else(|| offset_table.get::<Option<i32>>("dx").ok().flatten())
            .unwrap_or(0);
        let dy = offset_table
            .get::<Option<i32>>("y")
            .ok()
            .flatten()
            .or_else(|| offset_table.get::<Option<i32>>("dy").ok().flatten())
            .unwrap_or(0);
        PopupOffset::new(dx, dy)
    })
}

pub(super) fn parse_popup_spec(
    lua: &Lua,
    val: Option<mlua::Value>,
) -> mlua::Result<Option<PopupSpec>> {
    let Some(val) = val else {
        return Ok(None);
    };
    match val {
        mlua::Value::UserData(user_data) => Ok(popup_from_userdata(&user_data)),
        mlua::Value::Table(table) => parse_popup_table(lua, table).map(Some),
        _ => Ok(None),
    }
}

/// The popup a `ui.popup` value stands for, or a popup showing a node built with `ui.*`; none
/// for other userdata.
fn popup_from_userdata(user_data: &mlua::AnyUserData) -> Option<PopupSpec> {
    if let Ok(popup_ud) = user_data.borrow::<LuaPopup>() {
        return Some(popup_ud.0.clone());
    }
    let vnode_ud = user_data.borrow::<LuaVNode>().ok()?;
    Some(PopupSpec::new(Box::new(vnode_ud.0.clone())))
}

/// The popup `table` describes: its `content`, with its `anchor` and `offset`. A missing
/// `content` reads as nil, which is no node and so an error; `node` is read instead only when
/// reading `content` itself errors, and when that errors too the table itself is the content.
fn parse_popup_table(lua: &Lua, table: mlua::Table) -> mlua::Result<PopupSpec> {
    let Ok(content_val) = table
        .get::<mlua::Value>("content")
        .or_else(|_| table.get::<mlua::Value>("node"))
    else {
        let node = value_to_vnode(lua, mlua::Value::Table(table))?;
        return Ok(PopupSpec::new(Box::new(node)));
    };
    let content = Box::new(value_to_vnode(lua, content_val)?);
    let anchor_str: Option<String> = table.get("anchor").ok();
    let anchor = anchor_direction_named(anchor_str.as_deref());
    let offset = parse_offset(&table);
    Ok(PopupSpec::new(content)
        .with_anchor(anchor)
        .with_offset(offset))
}

/// The side `name` names, case-sensitively; `Auto` for any other name or none.
fn anchor_direction_named(name: Option<&str>) -> AnchorDirection {
    match name {
        Some("top") => AnchorDirection::Top,
        Some("bottom") => AnchorDirection::Bottom,
        Some("left") => AnchorDirection::Left,
        Some("right") => AnchorDirection::Right,
        _ => AnchorDirection::Auto,
    }
}
