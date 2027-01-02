use super::bar::set_bar;
use super::dsl_audio::AUDIO_NAMESPACE;
use super::dsl_brightness::BRIGHTNESS_NAMESPACE;
use super::dsl_format::FORMAT_NAMESPACE;
use super::dsl_hyprland::HYPRLAND_NAMESPACE;
use super::dsl_metrics::METRICS_NAMESPACE;
use super::dsl_mpris::{MPRIS_NAMESPACE, SYS_MPRIS_NAMESPACE};
use super::dsl_notifications::NOTIFICATIONS_NAMESPACE;
use super::dsl_popup::POPUP_NAMESPACE;
use super::dsl_store::STORE_NAMESPACE;
use super::dsl_systray::SYSTRAY_NAMESPACE;
use super::dsl_time::TIME_NAMESPACE;
use cranky_module_runtime::ports::BarView;
use cranky_primitives::geometry::Size;
use cranky_primitives::{ScriptMonitorInfo, ScriptWorkspaceId};
use rhai::{Dynamic, EvalAltResult, Scope};

/// Whether `error` only says the script defines no function `name`, which an optional function
/// such as `init` or `refresh` may do.
pub(super) fn is_missing(error: &EvalAltResult, ast: &rhai::AST, name: &str) -> bool {
    let not_found = matches!(
        error,
        EvalAltResult::ErrorFunctionNotFound(function_name, ..) if function_name == name
    );
    not_found && !ast.iter_functions().any(|function| function.name == name)
}

pub(super) fn monitor_info_to_rhai_map(info: &ScriptMonitorInfo) -> rhai::Map {
    let mut map = rhai::Map::new();
    let size = info.size();
    map.insert("id".into(), Dynamic::from(info.id().as_str().to_string()));
    map.insert("name".into(), Dynamic::from(info.display_name()));
    map.insert("width".into(), length_value(size.as_ref().map(Size::width)));
    map.insert(
        "height".into(),
        length_value(size.as_ref().map(Size::height)),
    );
    map.insert(
        "scale".into(),
        Dynamic::from(f64::from(info.scale().value())),
    );
    map.insert("is_focused".into(), Dynamic::from(info.is_focused()));
    map.insert(
        "active_workspace_id".into(),
        workspace_id_value(info.active_workspace_id()),
    );
    map.insert(
        "special_workspace_id".into(),
        special_workspace_value(info.special_workspace_id()),
    );
    map
}

/// A monitor's width or height as a script sees it: an integer, or unit while it is unknown.
fn length_value(length: Option<u32>) -> Dynamic {
    length.map_or(Dynamic::UNIT, |length| Dynamic::from(i64::from(length)))
}

/// A workspace id as a script sees it: an integer, or unit when there is none.
fn workspace_id_value(workspace_id: Option<i32>) -> Dynamic {
    workspace_id.map_or(Dynamic::UNIT, |workspace_id| {
        Dynamic::from(i64::from(workspace_id))
    })
}

/// A special workspace as a script sees it: an integer, its name, or unit when there is none.
fn special_workspace_value(special: Option<&ScriptWorkspaceId>) -> Dynamic {
    match special {
        Some(ScriptWorkspaceId::Number(number)) => Dynamic::from(i64::from(*number)),
        Some(ScriptWorkspaceId::Name(name)) => Dynamic::from(name.clone()),
        None => Dynamic::UNIT,
    }
}

/// `props` as an element of the kind `element_type`.
pub(super) fn with_type(mut props: rhai::Map, element_type: &'static str) -> rhai::Map {
    props.insert("type".into(), Dynamic::from(element_type));
    props
}

pub(super) fn create_initial_scope() -> Scope<'static> {
    let mut scope = Scope::new();

    let ui_map = initial_ui_map();
    let signals_map = rhai::Map::new();
    let config_map = rhai::Map::new();
    let sys_map = initial_sys_map();

    // cranky
    let mut cranky_map = rhai::Map::new();
    cranky_map.insert("ui".into(), Dynamic::from(ui_map.clone()));
    cranky_map.insert("signals".into(), Dynamic::from(signals_map.clone()));
    cranky_map.insert("config".into(), Dynamic::from(config_map.clone()));
    cranky_map.insert("sys".into(), Dynamic::from(sys_map.clone()));

    scope.push("cranky", cranky_map);
    scope.push("ui", ui_map);
    scope.push("signals", signals_map);
    scope.push("config", config_map);
    scope.push("sys", sys_map);
    set_bar(&mut scope, &BarView::default());

    scope
}

/// The `ui` map a script starts with: an empty `element` map and the `action` map whose `_ns`
/// marks `ui.action` calls, holding the `hyprland` and `mpris` maps of `ui.action.hyprland` and `ui.action.mpris`.
fn initial_ui_map() -> rhai::Map {
    let mut ui_map = rhai::Map::new();
    let ui_element_map = rhai::Map::new();
    let mut ui_action_map = rhai::Map::new();
    ui_action_map.insert("_ns".into(), Dynamic::from("ui.action"));
    let mut ui_hyprland_map = rhai::Map::new();
    ui_hyprland_map.insert("_ns".into(), Dynamic::from(HYPRLAND_NAMESPACE));
    ui_action_map.insert("hyprland".into(), Dynamic::from(ui_hyprland_map));
    let mut ui_mpris_map = rhai::Map::new();
    ui_mpris_map.insert("_ns".into(), Dynamic::from(MPRIS_NAMESPACE));
    ui_action_map.insert("mpris".into(), Dynamic::from(ui_mpris_map));
    ui_map.insert("element".into(), Dynamic::from(ui_element_map));
    ui_map.insert("action".into(), Dynamic::from(ui_action_map));
    ui_map
}

/// The maps of `sys` whose functions share their names with other maps, each under its key.
const SYS_NAMESPACES: [(&str, &str); 10] = [
    ("audio", AUDIO_NAMESPACE),
    ("brightness", BRIGHTNESS_NAMESPACE),
    ("metrics", METRICS_NAMESPACE),
    ("mpris", SYS_MPRIS_NAMESPACE),
    ("format", FORMAT_NAMESPACE),
    ("time", TIME_NAMESPACE),
    ("popup", POPUP_NAMESPACE),
    ("store", STORE_NAMESPACE),
    ("notifications", NOTIFICATIONS_NAMESPACE),
    ("systray", SYSTRAY_NAMESPACE),
];

/// An empty map whose `_ns` is `namespace`.
fn namespaced(namespace: &str) -> rhai::Map {
    let mut map = rhai::Map::new();
    map.insert("_ns".into(), Dynamic::from(namespace.to_string()));
    map
}

/// The `sys` map a script starts with: its `_ns` and empty `log` and `monitors` maps.
fn initial_sys_map() -> rhai::Map {
    let mut sys_map = rhai::Map::new();
    sys_map.insert("_ns".into(), Dynamic::from("sys"));
    let sys_log_map = rhai::Map::new();
    let sys_monitors_map = rhai::Map::new();
    sys_map.insert("log".into(), Dynamic::from(sys_log_map));
    sys_map.insert("monitors".into(), Dynamic::from(sys_monitors_map));
    for (key, namespace) in SYS_NAMESPACES {
        sys_map.insert(key.into(), Dynamic::from(namespaced(namespace)));
    }
    sys_map
}
