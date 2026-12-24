pub(super) use super::parser_panel::parse_panel_spec;
pub(super) use super::vnode_parser::parse_popup_spec;
use super::vnode_parser::value_to_vnode;
use crate::adapters::shared::render::text_rejected_message;
use cranky_events::core::PointerButton;
use cranky_images::domain::source::ImageSrc;
use cranky_primitives::geometry::Size;
use cranky_primitives::{BinaryData, ModuleOptions};
use cranky_render::styling::domain::{ClassNameList, ElementId};
use cranky_render::vdom::domain::{
    ClickHandlers, ElementSelectors, ImageContent, Interactions, NodeKey, PanelSpec, PopupSpec,
    UiAction, VNode,
};
use mlua::{Lua, LuaSerdeExt};

pub(super) fn parse_ui_action(lua: &Lua, val: Option<mlua::Value>) -> Option<UiAction> {
    match val {
        Some(mlua::Value::Table(table)) => {
            let cmd: Result<UiAction, _> = lua.from_value(mlua::Value::Table(table));
            cmd.ok()
        }
        _ => None,
    }
}

fn parse_pixel_size(table: &mlua::Table) -> mlua::Result<Size> {
    let Some(size_table) = table.get::<Option<mlua::Table>>("pixel_size")? else {
        return Ok(Size::new(0, 0));
    };
    let width = size_table.get::<Option<u32>>("width")?.unwrap_or(0);
    let height = size_table.get::<Option<u32>>("height")?.unwrap_or(0);
    Ok(Size::new(width, height))
}

fn parse_image_data(lua: &Lua, table: &mlua::Table) -> BinaryData {
    match table.get::<mlua::Value>("data") {
        Ok(mlua::Value::String(lua_string)) => BinaryData::new(lua_string.as_bytes().to_vec()),
        Ok(val) => lua
            .from_value(val)
            .unwrap_or_else(|_| BinaryData::new(vec![])),
        Err(_) => BinaryData::new(vec![]),
    }
}

/// The picture of an image table: the source its `src` names, which wins over any `data`, with
/// its `fallback` node, else its `data` and `pixel_size`.
///
/// # Errors
///
/// Returns an error naming the type of a `src` that is not a string, or for a `fallback` that is
/// no node.
pub(super) fn parse_image_content(lua: &Lua, table: &mlua::Table) -> mlua::Result<ImageContent> {
    match table.get::<mlua::Value>("src")? {
        mlua::Value::String(src) => sourced_image(lua, table, ImageSrc::new(src.to_string_lossy())),
        mlua::Value::Nil => Ok(ImageContent::new(
            parse_image_data(lua, table),
            parse_pixel_size(table)?,
        )),
        other => Err(mlua::Error::runtime(format!(
            "invalid image src: {}, expected a string",
            other.type_name()
        ))),
    }
}

fn sourced_image(lua: &Lua, table: &mlua::Table, src: ImageSrc) -> mlua::Result<ImageContent> {
    let image = ImageContent::from_src(src);
    match table.get::<mlua::Value>("fallback")? {
        mlua::Value::Nil => Ok(image),
        fallback => Ok(image.with_fallback(value_to_vnode(lua, fallback)?)),
    }
}

/// The text of a text table: its `text` as a string or a number written out, empty when unset.
///
/// # Errors
///
/// Returns an error naming the type of a `text` that is neither.
pub(super) fn parse_text_content(table: &mlua::Table) -> mlua::Result<String> {
    match table.get::<mlua::Value>("text")? {
        mlua::Value::String(lua_string) => Ok(lua_string
            .to_str()
            .map_or_else(|_| String::new(), |text| text.to_string())),
        mlua::Value::Integer(integer) => Ok(integer.to_string()),
        mlua::Value::Number(number) => Ok(number.to_string()),
        mlua::Value::Nil => Ok(String::new()),
        other => Err(mlua::Error::runtime(text_rejected_message(
            other.type_name(),
        ))),
    }
}

pub(super) fn parse_module_options(lua: &Lua, table: &mlua::Table) -> mlua::Result<ModuleOptions> {
    Ok(table
        .get::<Option<mlua::Value>>("options")?
        .and_then(|opts_val| lua.from_value(opts_val).ok())
        .unwrap_or_default())
}

fn parse_click_handlers(lua: &Lua, val: Option<mlua::Value>) -> Option<ClickHandlers> {
    let Some(mlua::Value::Table(table)) = val else {
        return None;
    };

    let mut handlers = ClickHandlers::new();

    for (key, value) in table.pairs::<mlua::Value, mlua::Value>().flatten() {
        if let Some(btn) = pointer_button_of_key(&key)
            && let Some(cmd) = parse_ui_action(lua, Some(value))
        {
            handlers.insert(btn, cmd);
        }
    }

    if !handlers.is_empty() {
        return Some(handlers);
    }

    parse_ui_action(lua, Some(mlua::Value::Table(table))).map(ClickHandlers::from_single)
}

/// The button an `on_click` key names: a button name or number as a string, or a number.
fn pointer_button_of_key(key: &mlua::Value) -> Option<PointerButton> {
    match key {
        mlua::Value::String(lua_string) => lua_string
            .to_str()
            .ok()
            .as_deref()
            .and_then(PointerButton::from_name),
        mlua::Value::Integer(integer) => u32::try_from(*integer).ok().map(PointerButton::from_raw),
        mlua::Value::Number(number) => pointer_button_of_number(*number),
        _ => None,
    }
}

/// The button a whole, non-negative `number` within `u32` names.
fn pointer_button_of_number(number: f64) -> Option<PointerButton> {
    if number >= 0.0 && number.fract() == 0.0 && number <= f64::from(u32::MAX) {
        Some(PointerButton::from_raw(
            cranky_primitives::numeric::f32_to_u32(cranky_primitives::numeric::f64_to_f32(number)),
        ))
    } else {
        None
    }
}

/// What a script attaches to an element besides its kind, its selectors and its interactions:
/// the popup and the panel it opens and its reconciliation key, each absent when not set.
pub(super) struct NodeAttachments {
    popup: Option<PopupSpec>,
    panel: Option<PanelSpec>,
    key: Option<NodeKey>,
}

impl NodeAttachments {
    /// `node` with the popup, the panel and the key attached, each when set.
    pub(super) fn attach_to(self, mut node: VNode) -> VNode {
        if let Some(popup_spec) = self.popup {
            node = node.with_popup(popup_spec);
        }
        if let Some(panel_spec) = self.panel {
            node = node.with_panel(panel_spec);
        }
        if let Some(node_key) = self.key {
            node = node.with_key(node_key);
        }
        node
    }
}

type CommonProps = (ElementSelectors, Interactions, NodeAttachments);

pub(super) fn parse_common_props(lua: &Lua, table: &mlua::Table) -> mlua::Result<CommonProps> {
    let class = table
        .get::<Option<String>>("class")?
        .and_then(|class_names| ClassNameList::parse_lenient(&class_names));
    let id = table
        .get::<Option<String>>("id")?
        .and_then(|raw_id| ElementId::new(raw_id).ok());
    let on_click = parse_click_handlers(lua, table.get::<Option<mlua::Value>>("on_click")?);
    let on_hover = parse_ui_action(lua, table.get::<Option<mlua::Value>>("on_hover")?);
    let on_scroll = parse_ui_action(lua, table.get::<Option<mlua::Value>>("on_scroll")?);
    let tooltip = match table.get::<Option<mlua::Value>>("tooltip")? {
        Some(mlua::Value::Nil) | None => None,
        Some(val) => Some(Box::new(value_to_vnode(lua, val)?)),
    };
    let popup = parse_popup_spec(lua, table.get::<Option<mlua::Value>>("popup")?)?;
    let panel = parse_panel_spec(lua, table.get::<Option<mlua::Value>>("panel")?)?;
    // Reconciliation identity, distinct from `id` (a CSS selector). A module
    // rendering a variable-length list sets this so the layout and vdom
    // reconcilers can track a child across insertions/removals instead of by
    // position — see `NodeKey` for the "all siblings keyed, or none" policy.
    let key = table
        .get::<Option<String>>("key")?
        .and_then(|raw_key| NodeKey::new(raw_key).ok());
    Ok((
        ElementSelectors::new(class, id),
        Interactions::new(on_click, on_hover, tooltip).with_scroll(on_scroll),
        NodeAttachments { popup, panel, key },
    ))
}
