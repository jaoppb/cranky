//! Tests of the metrics module's popup and of the `metrics_popup` dashboard it embeds, each one
//! run against both the Lua and the Rhai script so the two stay mirrored.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::Config;
use cranky_events::signals::{ProcessWatch, SignalHub, SignalKind};
use cranky_events::state::metrics::MetricsState;
use cranky_module_runtime::ports::{AnyModulePort, ScriptArgs, ScriptCtx};
use cranky_primitives::{FunctionName, ModuleOptions, MonitorId};
use cranky_render::vdom::domain::{NodeTag, VNodeKind};

pub(super) const ENGINES: [&str; 2] = ["lua", "rhai"];

/// A state read from the default one with the fields of `changes` replaced.
pub(super) fn state_with(changes: &serde_json::Value) -> MetricsState {
    let mut json = serde_json::to_value(MetricsState::default()).unwrap();
    for (key, value) in changes.as_object().unwrap() {
        json[key] = value.clone();
    }
    serde_json::from_value(json).unwrap()
}

/// The built-in `name` for `engine`, refreshed with `state`.
pub(super) fn module_with(name: &str, engine: &str, state: MetricsState) -> Box<dyn AnyModulePort> {
    let env = get_test_env();
    let mut module = init_builtin(&env, (name, engine), ModuleOptions::default());
    let hub = SignalHub::new(Config::default());
    hub.metrics_tx().send(state).unwrap();
    module.refresh(&hub, &[SignalKind::Metrics]);
    module
}

/// Calls `function` of `module` with the monitor `monitor`, or with none.
fn call(module: &mut dyn AnyModulePort, function: &str, monitor: Option<&str>) {
    let name = FunctionName::new(function);
    let monitor = monitor.map(MonitorId::new);
    let args = ScriptArgs::new(ScriptCtx::click(monitor.as_ref()), &[]);
    module.call_function_with_args(&name, &args).unwrap();
}

/// Whether `module` renders a popup embedding `metrics_popup` on `monitor`.
fn popup_open(module: &dyn AnyModulePort, monitor: &str) -> bool {
    let root = render_on(module, monitor);
    let Some(popup) = root.popup() else {
        return false;
    };
    let VNodeKind::Module { name, .. } = popup.content().kind() else {
        panic!("a module in the popup: {:?}", popup.content());
    };
    assert_eq!(name.as_str(), "metrics_popup");
    true
}

#[test]
fn test_a_click_toggles_a_popup_on_one_monitor_lua_and_rhai() {
    for engine in ENGINES {
        let mut module = module_with("metrics", engine, state_with(&serde_json::json!({})));
        assert!(!popup_open(module.as_ref(), "DP-1"), "{engine}");

        call(module.as_mut(), "toggle_popup", Some("DP-1"));
        assert!(popup_open(module.as_ref(), "DP-1"), "{engine}");
        assert!(!popup_open(module.as_ref(), "DP-2"), "{engine}");

        call(module.as_mut(), "toggle_popup", Some("DP-1"));
        assert!(!popup_open(module.as_ref(), "DP-1"), "{engine}");
    }
}

#[test]
fn test_the_module_has_a_click_handler_that_opens_the_popup_lua_and_rhai() {
    for engine in ENGINES {
        let module = module_with("metrics", engine, state_with(&serde_json::json!({})));
        let root = render_on(module.as_ref(), "DP-1");
        assert_eq!(root.tag(), NodeTag::Flex, "{engine}");
        assert!(root.on_click().is_some(), "{engine}");
    }
}

#[test]
fn test_processes_are_watched_only_while_a_popup_is_open_lua_and_rhai() {
    for engine in ENGINES {
        let mut module = module_with("metrics", engine, state_with(&serde_json::json!({})));
        assert_eq!(module.take_process_watch(), None, "{engine}");

        call(module.as_mut(), "toggle_popup", Some("DP-1"));
        assert_eq!(module.take_process_watch(), Some(ProcessWatch::Start));
        call(module.as_mut(), "toggle_popup", Some("DP-2"));
        call(module.as_mut(), "toggle_popup", Some("DP-1"));
        assert_eq!(module.take_process_watch(), Some(ProcessWatch::Start));

        call(module.as_mut(), "on_popup_dismiss", Some("DP-2"));
        assert_eq!(module.take_process_watch(), Some(ProcessWatch::Stop));
    }
}

#[test]
fn test_dismissing_the_last_monitor_stops_the_watch_lua_and_rhai() {
    for engine in ENGINES {
        let mut module = module_with("metrics", engine, state_with(&serde_json::json!({})));
        call(module.as_mut(), "toggle_popup", Some("DP-1"));
        call(module.as_mut(), "toggle_popup", Some("DP-2"));
        call(module.as_mut(), "on_popup_dismiss", Some("DP-1"));
        assert!(popup_open(module.as_ref(), "DP-2"), "{engine}");
        call(module.as_mut(), "on_popup_dismiss", Some("DP-2"));
        assert_eq!(module.take_process_watch(), Some(ProcessWatch::Stop));
        assert!(!popup_open(module.as_ref(), "DP-1"), "{engine}");
    }
}

#[test]
fn test_both_module_subscribe_to_what_they_need_lua_and_rhai() {
    for engine in ENGINES {
        let metrics = module_with("metrics", engine, MetricsState::default());
        assert_eq!(
            metrics.subscriptions(),
            [SignalKind::Metrics, SignalKind::Metrics]
        );
        let popup = module_with("metrics_popup", engine, MetricsState::default());
        assert_eq!(popup.subscriptions(), [SignalKind::Metrics]);
    }
}

/// The texts of the dashboard of `engine` after the calls `calls` on it.
fn dashboard(engine: &str, state: MetricsState, calls: &[&str]) -> Vec<String> {
    let mut module = module_with("metrics_popup", engine, state);
    for function in calls {
        call(module.as_mut(), function, None);
    }
    let mut texts = Vec::new();
    collect_texts(&render_on(module.as_ref(), "DP-1"), &mut texts);
    texts
}

/// A state with two cores, memory, a swap, two processes and every device list filled.
pub(super) fn busy_state(process_sort: &str) -> MetricsState {
    let config = serde_json::json!({ "temperature": "celsius", "process_sort": process_sort });
    state_with(&serde_json::json!({
        "cpu_usage": 25.0,
        "per_core": [50.0, 100.0],
        "memory_used": 1024,
        "memory_total": 2048,
        "swap_used": 512,
        "swap_total": 1024,
        "disks": [{ "name": "sda", "mount_point": "/", "total_bytes": 1000,
                    "available_bytes": 750, "used_bytes": 250 }],
        "interfaces": [{ "name": "wlan0", "tx": 200, "rx": 1536 }],
        "sensors": [{ "label": "k10temp Tctl", "temperature": 61.5 }],
        "processes": {
            "by_cpu": [{ "pid": 7, "name": "busy", "cpu": 80.0, "memory_bytes": 2048 },
                       { "pid": 9, "name": "big", "cpu": 5.0, "memory_bytes": 4096 }],
            "by_memory": [{ "pid": 9, "name": "big", "cpu": 5.0, "memory_bytes": 4096 },
                          { "pid": 7, "name": "busy", "cpu": 80.0, "memory_bytes": 2048 }],
        },
        "config": config,
    }))
}

/// What the dashboard shows for `busy_state`, text by text, sorted by CPU: the CPU card, the
/// Memory and Disks card, the Processes card, then the Network and Sensors card.
const BUSY_DASHBOARD: [&str; 35] = [
    "CPU",
    "ALL",
    "25%",
    "0",
    "50%",
    "1",
    "100%",
    "MEMORY",
    "RAM",
    "1.0 KB / 2.0 KB",
    "SWP",
    "512.0 B / 1.0 KB",
    "DISKS",
    "/",
    "250.0 B / 1000.0 B",
    "PROCESSES",
    "BY CPU",
    "PID",
    "NAME",
    "CPU",
    "MEM",
    "7",
    "busy",
    "80.0%",
    "2.0 KB",
    "9",
    "big",
    "5.0%",
    "4.0 KB",
    "NETWORK",
    "wlan0",
    "\u{f072e}1.5 KB/s \u{f0737}200.0 B/s",
    "SENSORS",
    "k10temp Tctl",
    "61.5°C",
];

#[test]
fn test_the_dashboard_lists_cpu_memory_processes_and_devices_lua_and_rhai() {
    for engine in ENGINES {
        assert_eq!(
            dashboard(engine, busy_state("cpu"), &[]),
            BUSY_DASHBOARD,
            "{engine}"
        );
    }
}

/// The toggle text and the PID of the first process of `texts`, right after the `MEM` heading.
fn sort_and_first_pid(texts: &[String]) -> (String, String) {
    let after = |label: &str| {
        texts
            .iter()
            .skip_while(|text| *text != label)
            .nth(1)
            .unwrap()
            .clone()
    };
    (after("PROCESSES"), after("MEM"))
}

#[test]
fn test_the_sort_toggle_switches_between_cpu_and_memory_lua_and_rhai() {
    for engine in ENGINES {
        let by_memory = dashboard(engine, busy_state("cpu"), &["toggle_sort"]);
        assert_eq!(
            sort_and_first_pid(&by_memory),
            ("BY MEM".to_string(), "9".to_string()),
            "{engine}"
        );
        let back = dashboard(engine, busy_state("cpu"), &["toggle_sort", "toggle_sort"]);
        assert_eq!(
            sort_and_first_pid(&back),
            ("BY CPU".to_string(), "7".to_string()),
            "{engine}"
        );
    }
}

#[test]
fn test_process_sort_in_the_config_picks_the_first_view_lua_and_rhai() {
    for engine in ENGINES {
        let texts = dashboard(engine, busy_state("memory"), &[]);
        assert_eq!(sort_and_first_pid(&texts).0, "BY MEM", "{engine}");
        let toggled = dashboard(engine, busy_state("memory"), &["toggle_sort"]);
        assert_eq!(sort_and_first_pid(&toggled).0, "BY CPU", "{engine}");
    }
}

#[test]
fn test_sections_without_data_are_left_out_lua_and_rhai() {
    for engine in ENGINES {
        let state = state_with(&serde_json::json!({ "memory_used": 1024, "memory_total": 2048 }));
        let texts = dashboard(engine, state, &[]);
        for absent in ["SWP", "DISKS", "NETWORK", "SENSORS"] {
            assert!(
                !texts.iter().any(|text| text == absent),
                "{engine} {absent}"
            );
        }
        assert!(
            texts.contains(&"sampling. hold on.".to_string()),
            "{engine}"
        );
    }
}

#[test]
fn test_the_dashboard_is_empty_before_any_metrics_arrive_lua_and_rhai() {
    for engine in ENGINES {
        let env = get_test_env();
        let module = init_builtin(&env, ("metrics_popup", engine), ModuleOptions::default());
        let root = render_on(module.as_ref(), "DP-1");
        assert!(root.children().is_empty(), "{engine}");
    }
}
