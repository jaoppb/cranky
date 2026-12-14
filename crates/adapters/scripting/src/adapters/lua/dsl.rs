//! Builds the `VNode` of each `ui.*` element constructor from the value a Lua script passes.
//!
//! The containers are `flex`, `grid`, `rect` and `module`; the leaves are `text`, `progress` and `slider`.
use super::parser_props::{parse_common_props, parse_text_content};
use super::vnode_parser::{
    parse_module_params, parse_progress_bar, parse_slider_bar, parse_table_children, value_to_vnode,
};
use crate::adapters::shared::render::{empty_text, text_rejected_message};
use cranky_primitives::numeric::f64_to_f32;
use cranky_primitives::{ModuleName, ModuleOptions};
use cranky_render::styling::domain::{ClassNameList, Orientation, ProgressValue};
use cranky_render::vdom::domain::{
    ElementSelectors, Interactions, ModuleParams, ProgressBar, TextContent, VNode,
};
use mlua::Lua;

/// The keys that make a container table a full element specification, whose children are under
/// `children`, rather than a shorthand sequence of children.
const FULL_SPEC_KEYS: [&str; 11] = [
    "type",
    "class",
    "children",
    "id",
    "key",
    "on_click",
    "on_hover",
    "on_scroll",
    "tooltip",
    "popup",
    "panel",
];

pub(super) fn parse_flex_node(lua: &Lua, val: mlua::Value) -> mlua::Result<VNode> {
    let mlua::Value::Table(table) = val else {
        return Ok(VNode::new_flex(
            Vec::new(),
            ElementSelectors::default(),
            Interactions::default(),
        ));
    };

    if is_full_spec(&table)? {
        let children_vec = parse_table_children(lua, &table)?;
        let (selectors, interactions, attachments) = parse_common_props(lua, &table)?;
        let node = VNode::new_flex(children_vec, selectors, interactions);
        return Ok(attachments.attach_to(node));
    }

    Ok(VNode::new_flex(
        parse_sequence_children(lua, &table)?,
        ElementSelectors::default(),
        Interactions::default(),
    ))
}

pub(super) fn parse_grid_node(lua: &Lua, val: mlua::Value) -> mlua::Result<VNode> {
    let mlua::Value::Table(table) = val else {
        return Ok(VNode::new_grid(
            Vec::new(),
            ElementSelectors::default(),
            Interactions::default(),
        ));
    };

    if is_full_spec(&table)? {
        let children_vec = parse_table_children(lua, &table)?;
        let (selectors, interactions, attachments) = parse_common_props(lua, &table)?;
        let node = VNode::new_grid(children_vec, selectors, interactions);
        return Ok(attachments.attach_to(node));
    }

    Ok(VNode::new_grid(
        parse_sequence_children(lua, &table)?,
        ElementSelectors::default(),
        Interactions::default(),
    ))
}

/// Whether `table` has any of the keys of a full element specification.
fn is_full_spec(table: &mlua::Table) -> mlua::Result<bool> {
    for key in FULL_SPEC_KEYS {
        if table.contains_key(key)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The nodes of the sequence part of `table`, in order.
fn parse_sequence_children(lua: &Lua, table: &mlua::Table) -> mlua::Result<Vec<VNode>> {
    let mut children_vec = Vec::new();
    for pair in table.sequence_values::<mlua::Value>() {
        children_vec.push(value_to_vnode(lua, pair?)?);
    }
    Ok(children_vec)
}

pub(super) fn parse_rect_node(lua: &Lua, val: Option<mlua::Value>) -> mlua::Result<VNode> {
    match val {
        Some(mlua::Value::Table(table)) => {
            let (selectors, interactions, attachments) = parse_common_props(lua, &table)?;
            let node = VNode::new_rect(selectors, interactions);
            Ok(attachments.attach_to(node))
        }
        Some(mlua::Value::String(lua_string)) => {
            let class = lua_string
                .to_str()
                .ok()
                .and_then(|text| ClassNameList::parse_lenient(text.as_ref()));
            Ok(VNode::new_rect(
                ElementSelectors::new(class, None),
                Interactions::default(),
            ))
        }
        _ => Ok(VNode::new_rect(
            ElementSelectors::default(),
            Interactions::default(),
        )),
    }
}

pub(super) fn parse_module_node(lua: &Lua, val: mlua::Value) -> mlua::Result<VNode> {
    match val {
        mlua::Value::Table(table) => {
            let params = parse_module_params(lua, &table)?;
            let (selectors, interactions, attachments) = parse_common_props(lua, &table)?;
            let node = VNode::new_module(params, selectors, interactions);
            Ok(attachments.attach_to(node))
        }
        mlua::Value::String(lua_string) => {
            let name_str = lua_string
                .to_str()
                .map_or_else(|_| String::new(), |text| text.to_string());
            Ok(named_module_node(name_str))
        }
        _ => Ok(named_module_node(String::new())),
    }
}

/// A node embedding the module `name`, with no instance, options, selectors or interactions.
fn named_module_node(name: String) -> VNode {
    let params = ModuleParams::new(ModuleName::new(name), None, ModuleOptions::default());
    VNode::new_module(params, ElementSelectors::default(), Interactions::default())
}

pub(super) fn parse_text_node(
    lua: &Lua,
    val: mlua::Value,
    class_opt: Option<&str>,
) -> mlua::Result<VNode> {
    match val {
        mlua::Value::Table(table) => {
            let text_str = parse_text_content(&table)?;
            let (selectors, interactions, attachments) = parse_common_props(lua, &table)?;
            let node = VNode::new_text(TextContent::new(text_str), selectors, interactions);
            Ok(attachments.attach_to(node))
        }
        mlua::Value::String(lua_string) => {
            let text_str = lua_string
                .to_str()
                .map_or_else(|_| String::new(), |text| text.to_string());
            Ok(classed_text_node(text_str, class_opt))
        }
        mlua::Value::Integer(integer) => Ok(classed_text_node(integer.to_string(), class_opt)),
        mlua::Value::Number(number) => Ok(classed_text_node(number.to_string(), class_opt)),
        mlua::Value::Nil => Ok(empty_text()),
        other => {
            log_text_rejected(&text_rejected_message(other.type_name()));
            Ok(empty_text())
        }
    }
}

/// Logs a `ui.text` value that is neither a string, a number nor a table.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_text_rejected(message: &str) {
    tracing::error!("Lua ui.text: {message}");
}

/// A text node showing `text`, with the class names `class_opt` unless they do not parse.
fn classed_text_node(text: String, class_opt: Option<&str>) -> VNode {
    let class = class_opt.and_then(ClassNameList::parse_lenient);
    VNode::new_text(
        TextContent::new(text),
        ElementSelectors::new(class, None),
        Interactions::default(),
    )
}

/// The progress node of `ui.progress({ value = ..., orientation = ..., ... })`.
pub(super) fn parse_progress_table(lua: &Lua, table: &mlua::Table) -> mlua::Result<VNode> {
    let progress = parse_progress_bar(table)?;
    let (selectors, interactions, attachments) = parse_common_props(lua, table)?;
    let node = VNode::new_progress(progress, selectors, interactions);
    Ok(attachments.attach_to(node))
}

/// The slider node of `ui.slider({ value = ..., min = ..., on_change = ..., ... })`.
pub(super) fn parse_slider_table(lua: &Lua, table: &mlua::Table) -> mlua::Result<VNode> {
    let slider = parse_slider_bar(lua, table)?;
    let (selectors, interactions, attachments) = parse_common_props(lua, table)?;
    let node = VNode::new_progress(slider, selectors, interactions);
    Ok(attachments.attach_to(node))
}

/// The progress node of `ui.progress(value, orientation, class)`: a number fills that far in
/// the given orientation with the given class, anything else is an empty horizontal bar.
pub(super) fn progress_from_value(
    val: &mlua::Value,
    orientation_opt: Option<&str>,
    class_opt: Option<&str>,
) -> VNode {
    let Some(val_f32) = progress_fill(val) else {
        return VNode::new_progress(
            ProgressBar::new(ProgressValue::default(), Orientation::Horizontal),
            ElementSelectors::default(),
            Interactions::default(),
        );
    };
    let orientation = Orientation::parse_lenient(orientation_opt.unwrap_or("horizontal"));
    let class = class_opt.and_then(ClassNameList::parse_lenient);
    VNode::new_progress(
        ProgressBar::new(ProgressValue::new(val_f32).unwrap_or_default(), orientation),
        ElementSelectors::new(class, None),
        Interactions::default(),
    )
}

/// How far the value `val` fills a progress bar: a number as it is, an integer within `i32` as
/// that number and a larger one not at all; none for any other value.
fn progress_fill(val: &mlua::Value) -> Option<f32> {
    match val {
        mlua::Value::Number(number) => Some(f64_to_f32(*number)),
        mlua::Value::Integer(integer) => {
            Some(f64_to_f32(i32::try_from(*integer).map_or(0.0, f64::from)))
        }
        _ => None,
    }
}
