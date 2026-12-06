use crate::adapters::scripting::adapters::lua::{LuaMonitor, register_cranky_api};
use crate::shared::primitives::geometry::{Scale, Size};
use crate::shared::primitives::{MonitorId, ScriptMonitorInfo, ScriptWorkspaceId};
use mlua::Lua;

const NAMESPACES_SCRIPT: &str = r#"
        assert(type(cranky) == "table", "cranky must be table")
        assert(type(cranky.ui) == "table", "cranky.ui must be table")
        assert(type(cranky.ui.element) == "table", "cranky.ui.element must be table")
        assert(type(cranky.ui.action) == "table", "cranky.ui.action must be table")
        assert(type(cranky.signals) == "table", "cranky.signals must be table")
        assert(type(cranky.config) == "table", "cranky.config must be table")
        assert(type(cranky.sys) == "table", "cranky.sys must be table")

        -- Direct aliases
        assert(ui == cranky.ui, "ui must alias cranky.ui")
        assert(signals == cranky.signals, "signals must alias cranky.signals")
        assert(config == cranky.config, "config must alias cranky.config")
        assert(sys == cranky.sys, "sys must alias cranky.sys")

        -- Direct element aliases on ui
        assert(type(ui.flex) == "function", "ui.flex must be function")
        assert(type(ui.text) == "function", "ui.text must be function")
        assert(type(ui.grid) == "function", "ui.grid must be function")
        assert(type(ui.progress) == "function", "ui.progress must be function")
        assert(type(ui.rect) == "function", "ui.rect must be function")
        assert(type(ui.image) == "function", "ui.image must be function")
        assert(type(ui.module) == "function", "ui.module must be function")
        return true
    "#;

#[test]
fn test_lua_cranky_namespaces_and_aliases() {
    let lua = Lua::new();
    register_cranky_api(&lua).expect("Registration failed");

    let result = lua
        .load(NAMESPACES_SCRIPT)
        .eval::<bool>()
        .expect("Script evaluation failed");
    assert!(result);
}

#[test]
fn test_lua_ui_actions() {
    let lua = Lua::new();
    register_cranky_api(&lua).expect("Registration failed");

    let script = r#"
        local a1 = ui.action.exec("echo 123")
        local a2 = ui.action.call("toggle_popup")
        local a3 = ui.action.systray(5, "Primary")
        return { a1 = a1, a2 = a2, a3 = a3 }
    "#;
    let table = lua.load(script).eval::<mlua::Table>().unwrap();
    let exec_action: mlua::Table = table.get("a1").unwrap();
    assert_eq!(exec_action.get::<String>("Exec").unwrap(), "echo 123");

    let call_action: mlua::Table = table.get("a2").unwrap();
    assert_eq!(
        call_action.get::<String>("ScriptCall").unwrap(),
        "toggle_popup"
    );

    let systray_action: mlua::Table = table.get("a3").unwrap();
    let sub: mlua::Table = systray_action.get("SystrayAction").unwrap();
    assert_eq!(sub.get::<u32>("id").unwrap(), 5);
    assert_eq!(sub.get::<String>("action").unwrap(), "Primary");
}

const RICH_MONITOR_SCRIPT: &str = r#"
        assert(test_mon.id == "DP-1", "id field")
        assert(test_mon.name == "DP-1", "name field")
        assert(test_mon.width == 1920, "width field")
        assert(test_mon.height == 1080, "height field")
        assert(test_mon.scale == 1.5, "scale field")
        assert(test_mon.is_focused == true, "is_focused field")
        assert(test_unfocused.is_focused == false, "unfocused is_focused field")
        assert(test_mon.active_workspace_id == 1, "active_workspace_id field")
        assert(test_mon.special_workspace_id == 2, "special_workspace_id field")
        assert(tostring(test_mon) == "DP-1", "tostring()")
        return true
    "#;

#[test]
fn test_lua_rich_monitor_userdata() {
    let lua = Lua::new();
    let info = ScriptMonitorInfo::from_id(&MonitorId::new("DP-1"))
        .with_name("DP-1".to_string())
        .with_size(Size::new(1920, 1080))
        .with_scale(Scale::new(1.5))
        .with_focused(crate::shared::primitives::MonitorFocus::Focused)
        .with_workspaces(Some(1), Some(ScriptWorkspaceId::Number(2)));
    let mon = LuaMonitor(info);
    lua.globals().set("test_mon", mon).unwrap();
    let unfocused = LuaMonitor(ScriptMonitorInfo::from_id(&MonitorId::new("DP-2")));
    lua.globals().set("test_unfocused", unfocused).unwrap();

    let result = lua.load(RICH_MONITOR_SCRIPT).eval::<bool>().unwrap();
    assert!(result);
}

#[test]
fn test_lua_monitor_without_a_name_is_named_after_its_id() {
    let lua = Lua::new();
    let info = ScriptMonitorInfo::from_id(&MonitorId::new("DP-3")).with_name(String::new());
    lua.globals().set("unnamed", LuaMonitor(info)).unwrap();

    let name = lua.load("return unnamed.name").eval::<String>().unwrap();
    assert_eq!(name, "DP-3");
}

/// A special workspace Hyprland reports without a number reaches scripts as its name.
#[test]
fn test_lua_monitor_special_workspace_without_number_is_its_name() {
    let lua = Lua::new();
    let info = ScriptMonitorInfo::from_id(&MonitorId::new("DP-1")).with_workspaces(
        Some(1),
        Some(ScriptWorkspaceId::Name("special:magic".into())),
    );
    lua.globals().set("test_mon", LuaMonitor(info)).unwrap();
    let name: String = lua
        .load("return test_mon.special_workspace_id")
        .eval()
        .unwrap();
    assert_eq!(name, "special:magic");
}
