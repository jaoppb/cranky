//! Tests of the built-in workspace widget, each one run against both the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::{collect_texts, get_test_env, init_builtin, render_on};
use cranky_config::domain::Config;
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_primitives::{ModuleOptions, MonitorId};
use cranky_render::vdom::domain::VNode;

/// Workspace 7 shown on `DP-1`, the special workspace `special:old` numbered -98, and the
/// special workspace `special:magic` with no number; `open` is the one open on the monitor.
fn state_with_special_workspaces(
    open: Option<cranky_events::state::workspaces::WorkspaceId>,
) -> cranky_events::signals::HyprlandState {
    use cranky_events::state::workspaces::{
        Monitor, MonitorName, Workspace, WorkspaceId, WorkspaceName,
    };
    let dp1 = MonitorName::new("DP-1");
    let workspaces = [
        (WorkspaceId::new(7), "7"),
        (WorkspaceId::special("special:magic"), "special:magic"),
        (WorkspaceId::new(-98), "special:old"),
    ]
    .into_iter()
    .map(|(id, name)| {
        let workspace = Workspace::new(id.clone(), WorkspaceName::new(name), Some(dp1.clone()));
        (id, workspace)
    })
    .collect();
    let monitor = Monitor::new(dp1.clone(), WorkspaceId::new(7), open);
    cranky_events::signals::HyprlandState::new(
        workspaces,
        [(dp1.clone(), monitor)].into(),
        Some(dp1),
    )
}

/// Renders the built-in workspace widget of `engine` on `DP-1` over the Hyprland state `state`.
fn render_workspace(engine: &str, state: cranky_events::signals::HyprlandState) -> VNode {
    let env = get_test_env();
    let mut module = init_builtin(&env, ("workspace", engine), ModuleOptions::default());
    let hub = SignalHub::new(Config::default());
    hub.hyprland_tx().send(state).unwrap();
    let mut scales = hub.monitor_scales_rx().borrow().clone();
    scales.insert(MonitorId::new("DP-1"), cranky_primitives::Scale::new(1.0));
    hub.monitor_scales_tx().send(scales).unwrap();
    module.refresh(&hub, &[SignalKind::Hyprland]);
    render_on(module.as_ref(), "DP-1")
}

/// Each workspace item of `bar` as its text, element id, class list and click handler, in debug
/// form.
fn workspace_items(bar: &VNode) -> Vec<(String, String, String, String)> {
    bar.children()
        .iter()
        .map(|item| {
            let mut texts = Vec::new();
            collect_texts(item, &mut texts);
            (
                texts.join(""),
                format!("{:?}", item.element_id()),
                format!("{:?}", item.class_names()),
                format!("{:?}", item.on_click()),
            )
        })
        .collect()
}

/// Regular workspaces come first, then numbered specials, then specials known only by name; the
/// open special is the active item, its id has no colon, and its click toggles it by name.
#[test]
fn test_workspace_widget_orders_and_marks_special_workspaces_lua_and_rhai() {
    use cranky_events::state::workspaces::WorkspaceId;
    for engine in ["lua", "rhai"] {
        let open = Some(WorkspaceId::special("special:magic"));
        let items = workspace_items(&render_workspace(
            engine,
            state_with_special_workspaces(open),
        ));
        let labels: Vec<_> = items.iter().map(|item| item.0.as_str()).collect();
        assert_eq!(labels, ["7", "old", "magic"], "{engine}");
        let magic = &items[2];
        assert!(magic.1.contains("ws-special-magic"), "{engine}: {magic:?}");
        assert!(magic.2.contains("active"), "{engine}: {magic:?}");
        assert!(
            magic.3.contains("toggle_special(\\\"magic\\\")"),
            "{engine}: {magic:?}"
        );
        assert!(!items[0].2.contains("active"), "{engine}: {:?}", items[0]);
    }
}

/// With no special workspace open, the regular workspace is the active item.
#[test]
fn test_workspace_widget_activates_the_regular_workspace_when_no_special_is_open_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let items = workspace_items(&render_workspace(
            engine,
            state_with_special_workspaces(None),
        ));
        assert!(items[0].2.contains("active"), "{engine}: {:?}", items[0]);
        assert!(!items[2].2.contains("active"), "{engine}: {:?}", items[2]);
    }
}
