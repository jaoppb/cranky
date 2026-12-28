use super::api_notifications::notifications_action;
use super::api_systray::systray_menu_action;
use super::bound_value::to_script_value;
use super::convert::{LuaPanel, LuaPopup, LuaVNode, to_lua};
use super::dsl::{
    parse_flex_node, parse_grid_node, parse_module_node, parse_progress_table, parse_rect_node,
    parse_slider_table, parse_text_node, progress_from_value,
};
use super::parser_props::{
    parse_common_props, parse_image_content, parse_panel_spec, parse_popup_spec,
};
use crate::adapters::shared::bar_command::{MonitorOption, command_from};
use crate::adapters::shared::mpris::VALUE_VERBS;
use cranky_events::state::mpris::{MprisCommand, MprisControl, MprisNumber, PlayerName};
use cranky_events::state::workspaces::HyprlandDispatch;
use cranky_render::vdom::domain::VNode;
use mlua::{Lua, LuaSerdeExt};

macro_rules! set_table_aliases {
    ($table:expr, $value:expr, $($key:literal),*) => {
        $(
            $table.set($key, $value.clone())?;
        )*
    };
}

pub(super) fn create_ui_action_table(lua: &Lua) -> mlua::Result<mlua::Table> {
    let action_table = lua.create_table()?;
    action_table.set("exec", lua.create_function(exec_action)?)?;
    let call_fn = lua.create_function(script_call_action)?;
    set_table_aliases!(
        action_table,
        call_fn,
        "call",
        "script_call",
        "call_script",
        "func"
    );
    action_table.set("systray", lua.create_function(systray_action)?)?;
    action_table.set("systray_menu", lua.create_function(systray_menu_action)?)?;
    let surface = lua.create_function(bar_action)?;
    action_table.set("surface", surface.clone())?;
    action_table.set("bar", surface)?;
    action_table.set("hyprland", create_hyprland_action_table(lua)?)?;
    action_table.set("mpris", create_mpris_action_table(lua)?)?;
    action_table.set("notifications", lua.create_function(notifications_action)?)?;
    Ok(action_table)
}

/// `ui.action.hyprland`: `toggle_special(name)` and `focus_workspace(id)`, the actions sending
/// that dispatcher to Hyprland with its argument as data, never through a shell.
fn create_hyprland_action_table(lua: &Lua) -> mlua::Result<mlua::Table> {
    let table = lua.create_table()?;
    let toggle =
        |lua: &Lua, name: String| hyprland_action(lua, &HyprlandDispatch::ToggleSpecial(name));
    table.set("toggle_special", lua.create_function(toggle)?)?;
    let focus = |lua: &Lua, id: i32| hyprland_action(lua, &HyprlandDispatch::FocusWorkspace(id));
    table.set("focus_workspace", lua.create_function(focus)?)?;
    Ok(table)
}

/// The action sending `dispatch` to Hyprland.
fn hyprland_action(lua: &Lua, dispatch: &HyprlandDispatch) -> mlua::Result<mlua::Table> {
    let table = lua.create_table()?;
    table.set("Hyprland", to_lua(lua, dispatch)?)?;
    Ok(table)
}

/// `ui.action.mpris`: `play_pause(player)`, `next`, `previous`, `play`, `pause` and `stop`, and
/// `seek`, `set_position`, `set_volume` and `step_volume` with a number after the player, the
/// actions asking a media player over D-Bus, never through a shell.
fn create_mpris_action_table(lua: &Lua) -> mlua::Result<mlua::Table> {
    let table = lua.create_table()?;
    for (name, command) in MPRIS_VERBS {
        let function = move |lua: &Lua, player: String| {
            mpris_action(lua, &MprisControl::new(PlayerName::new(player), command))
        };
        table.set(name, lua.create_function(function)?)?;
    }
    for (name, command) in VALUE_VERBS {
        let function = move |lua: &Lua, (player, value): (String, f64)| {
            let command = command(MprisNumber::new(value));
            mpris_action(lua, &MprisControl::new(PlayerName::new(player), command))
        };
        table.set(name, lua.create_function(function)?)?;
    }
    Ok(table)
}

/// The `ui.action.mpris` verbs without a number and the command each one sends.
const MPRIS_VERBS: [(&str, MprisCommand); 6] = [
    ("play_pause", MprisCommand::PlayPause),
    ("next", MprisCommand::Next),
    ("previous", MprisCommand::Previous),
    ("play", MprisCommand::Play),
    ("pause", MprisCommand::Pause),
    ("stop", MprisCommand::Stop),
];

/// The action sending `control` to a media player.
fn mpris_action(lua: &Lua, control: &MprisControl) -> mlua::Result<mlua::Table> {
    let table = lua.create_table()?;
    table.set("Mpris", to_lua(lua, control)?)?;
    Ok(table)
}

/// `ui.action.exec(cmd)`: the action running `cmd` as a shell command.
fn exec_action(lua: &Lua, cmd: String) -> mlua::Result<mlua::Table> {
    let table = lua.create_table()?;
    table.set("Exec", cmd)?;
    Ok(table)
}

/// `ui.action.call(name, ...)`: the action calling the script's function `name`, with the values
/// after it as its first arguments.
///
/// # Errors
///
/// A value that cannot be bound (a function, userdata, a table with other keys than a list or
/// string-keyed map, a number that is not finite, or one that nests too deep) raises an error.
fn script_call_action(
    lua: &Lua,
    (name, bound): (String, mlua::Variadic<mlua::Value>),
) -> mlua::Result<mlua::Table> {
    let table = lua.create_table()?;
    if bound.is_empty() {
        table.set("ScriptCall", name)?;
        return Ok(table);
    }
    let args = bound
        .iter()
        .map(to_script_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(mlua::Error::external)?;
    let call = lua.create_table()?;
    call.set("function", name)?;
    call.set("args", lua.to_value(&args)?)?;
    table.set("ScriptCall", call)?;
    Ok(table)
}

/// `ui.action.systray(id, action)`: the action asking tray item `id` for `action`, `"Primary"`
/// when not given.
fn systray_action(
    lua: &Lua,
    (id, action): (mlua::Value, Option<String>),
) -> mlua::Result<mlua::Table> {
    let id_str = systray_item_id(&id);
    let action_str = action.unwrap_or_else(|| "Primary".to_string());
    let table = lua.create_table()?;
    let sub = lua.create_table()?;
    sub.set("id", id_str)?;
    sub.set("action", action_str)?;
    table.set("SystrayAction", sub)?;
    Ok(table)
}

/// `ui.action.surface(verb, name [, opts])`, also named `ui.action.bar`: the action showing,
/// hiding or toggling the surface `name`,
/// on the clicked monitor unless `opts.monitor` names others.
fn bar_action(
    lua: &Lua,
    (verb, name, opts): (String, String, Option<mlua::Table>),
) -> mlua::Result<mlua::Table> {
    let command = bar_command(&verb, name, opts.as_ref())?;
    let table = lua.create_table()?;
    table.set("Bar", to_lua(lua, &command)?)?;
    Ok(table)
}

/// The command `verb`, `name` and the `monitor` of `opts` spell, or a script error.
pub(super) fn bar_command(
    verb: &str,
    name: String,
    opts: Option<&mlua::Table>,
) -> mlua::Result<cranky_render::vdom::domain::BarCommand> {
    let monitor = opts.map(monitor_option).transpose()?.flatten();
    command_from(verb, name, monitor).map_err(mlua::Error::runtime)
}

/// The `monitor` an `opts` table holds: a string, or a list of strings.
fn monitor_option(opts: &mlua::Table) -> mlua::Result<Option<MonitorOption>> {
    match opts.get::<mlua::Value>("monitor")? {
        mlua::Value::Nil => Ok(None),
        mlua::Value::String(name) => Ok(Some(MonitorOption::One(name.to_str()?.to_string()))),
        mlua::Value::Table(list) => {
            let names = list.sequence_values::<String>().collect::<Result<_, _>>()?;
            Ok(Some(MonitorOption::Many(names)))
        }
        _ => Err(mlua::Error::runtime(
            "opts.monitor must be an output name, \"all\" or a list of output names",
        )),
    }
}

/// The tray item id a script passed: a string, or a number written out; empty otherwise.
fn systray_item_id(id: &mlua::Value) -> String {
    match id {
        mlua::Value::String(lua_string) => lua_string
            .to_str()
            .map_or_else(|_| String::new(), |text| text.to_string()),
        mlua::Value::Integer(integer) => integer.to_string(),
        mlua::Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

pub(super) fn create_ui_element_table(lua: &Lua) -> mlua::Result<mlua::Table> {
    let element_table = lua.create_table()?;
    element_table.set("flex", lua.create_function(flex_element)?)?;
    element_table.set("grid", lua.create_function(grid_element)?)?;
    element_table.set("text", lua.create_function(text_element)?)?;
    element_table.set("progress", lua.create_function(progress_element)?)?;
    element_table.set("slider", lua.create_function(slider_element)?)?;
    element_table.set("rect", lua.create_function(rect_element)?)?;
    element_table.set(
        "image",
        lua.create_function(|lua, table: mlua::Table| image_element(lua, &table))?,
    )?;
    element_table.set("popup", lua.create_function(popup_element)?)?;
    element_table.set("panel", lua.create_function(panel_element)?)?;
    let module_fn = lua.create_function(module_element)?;
    set_table_aliases!(element_table, module_fn, "module", "load_module");
    Ok(element_table)
}

/// `ui.flex(...)`.
fn flex_element(lua: &Lua, val: mlua::Value) -> mlua::Result<LuaVNode> {
    Ok(LuaVNode(parse_flex_node(lua, val)?))
}

/// `ui.grid(...)`.
fn grid_element(lua: &Lua, val: mlua::Value) -> mlua::Result<LuaVNode> {
    Ok(LuaVNode(parse_grid_node(lua, val)?))
}

/// `ui.text(...)`.
fn text_element(
    lua: &Lua,
    (val, class_opt): (mlua::Value, Option<String>),
) -> mlua::Result<LuaVNode> {
    Ok(LuaVNode(parse_text_node(lua, val, class_opt.as_deref())?))
}

/// `ui.progress(...)`: a table describes the bar, any other value is how full it is.
fn progress_element(
    lua: &Lua,
    (val, orientation_opt, class_opt): (mlua::Value, Option<String>, Option<String>),
) -> mlua::Result<LuaVNode> {
    let node = match val {
        mlua::Value::Table(table) => parse_progress_table(lua, &table)?,
        other => progress_from_value(&other, orientation_opt.as_deref(), class_opt.as_deref()),
    };
    Ok(LuaVNode(node))
}

/// `ui.slider(...)`: a table describes the slider, any other value is its value, with the table
/// of the other options after it.
fn slider_element(
    lua: &Lua,
    (val, options): (mlua::Value, Option<mlua::Table>),
) -> mlua::Result<LuaVNode> {
    let table = match val {
        mlua::Value::Table(table) => table,
        other => {
            let described = options.unwrap_or(lua.create_table()?);
            described.set("value", other)?;
            described
        }
    };
    Ok(LuaVNode(parse_slider_table(lua, &table)?))
}

/// `ui.rect(...)`.
fn rect_element(lua: &Lua, val: Option<mlua::Value>) -> mlua::Result<LuaVNode> {
    Ok(LuaVNode(parse_rect_node(lua, val)?))
}

/// `ui.image({ data = ..., pixel_size = ... })` or `ui.image({ src = ... })`: an image reacts to
/// no click or hover.
fn image_element(lua: &Lua, table: &mlua::Table) -> mlua::Result<LuaVNode> {
    let image = parse_image_content(lua, table)?;
    let (selectors, interactions, attachments) = parse_common_props(lua, table)?;
    let node = VNode::new_image(image, selectors, interactions.into_tooltip());
    Ok(LuaVNode(attachments.attach_to(node)))
}

/// `ui.module(...)` and its aliases.
fn module_element(lua: &Lua, val: mlua::Value) -> mlua::Result<LuaVNode> {
    Ok(LuaVNode(parse_module_node(lua, val)?))
}

/// `ui.popup(...)`, an error for a value that describes no popup.
fn popup_element(lua: &Lua, val: mlua::Value) -> mlua::Result<LuaPopup> {
    let spec_opt = parse_popup_spec(lua, Some(val))?;
    spec_opt
        .map(LuaPopup)
        .ok_or_else(|| mlua::Error::RuntimeError("Invalid popup specification".to_string()))
}

/// `ui.panel(...)`, an error for a value that describes no panel.
fn panel_element(lua: &Lua, val: mlua::Value) -> mlua::Result<LuaPanel> {
    let spec_opt = parse_panel_spec(lua, Some(val))?;
    spec_opt
        .map(LuaPanel)
        .ok_or_else(|| mlua::Error::RuntimeError("Invalid panel specification".to_string()))
}
