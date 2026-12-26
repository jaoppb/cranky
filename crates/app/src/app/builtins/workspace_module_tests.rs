//! Tests of the built-in workspace module, each one run against both the Lua and the Rhai script
//! so the two stay mirrored.

use super::tests::{collect_texts, find_builtin, get_test_env, init_builtin, render_on};
use cranky_config::domain::{Config, EngineId, EngineSelection, ModuleConfig};
use cranky_events::signals::{SignalHub, SignalKind};
use cranky_module_runtime::test_support::ModulePortExt;
use cranky_primitives::{ModuleName, ModuleOptions, MonitorId};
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

/// Renders the built-in workspace module of `engine` on `DP-1` over the Hyprland state `state`.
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
fn test_workspace_module_orders_and_marks_special_workspaces_lua_and_rhai() {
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
            magic.3.contains("ToggleSpecial(\"magic\")"),
            "{engine}: {magic:?}"
        );
        assert!(!items[0].2.contains("active"), "{engine}: {:?}", items[0]);
    }
}

/// With no special workspace open, the regular workspace is the active item.
#[test]
fn test_workspace_module_activates_the_regular_workspace_when_no_special_is_open_lua_and_rhai() {
    for engine in ["lua", "rhai"] {
        let items = workspace_items(&render_workspace(
            engine,
            state_with_special_workspaces(None),
        ));
        assert!(items[0].2.contains("active"), "{engine}: {:?}", items[0]);
        assert!(!items[2].2.contains("active"), "{engine}: {:?}", items[2]);
    }
}

/// Renders the built-in workspace module of `engine` on `DP-1` inside the bar `bar`.
fn render_workspace_in_bar(
    engine: &str,
    state: cranky_events::signals::HyprlandState,
    bar: &cranky_module_runtime::ports::BarView,
) -> VNode {
    use super::vertical_bar_helper_tests::{init_in_bar, render_in_bar};
    let mut module = init_in_bar(("workspace", engine), ModuleOptions::default(), bar);
    let hub = SignalHub::new(Config::default());
    hub.hyprland_tx().send(state).unwrap();
    module.refresh(&hub, &[SignalKind::Hyprland]);
    render_in_bar(module.as_ref(), bar)
}

/// Checks the items of a vertical bar: the special labels are one character, the active state
/// and the clicks are kept.
fn assert_vertical_items(items: &[(String, String, String, String)], context: &str) {
    let labels: Vec<_> = items.iter().map(|item| item.0.as_str()).collect();
    assert_eq!(labels, ["7", "o", "m"], "{context}");
    assert!(items[2].2.contains("active"), "{context}: {:?}", items[2]);
    assert!(
        items[2].3.contains("ToggleSpecial(\"magic\")"),
        "{context}: {:?}",
        items[2]
    );
    assert!(
        items[0].3.contains("FocusWorkspace(7)"),
        "{context}: {:?}",
        items[0]
    );
}

/// In a vertical bar a special workspace shows its first character, its click keeps the full
/// name, the states are unchanged, and Lua and Rhai agree.
#[test]
fn test_a_vertical_bar_shortens_special_labels_and_keeps_states_and_clicks() {
    use super::vertical_bar_helper_tests::vertical_bar;
    use cranky_events::state::workspaces::WorkspaceId;
    use cranky_primitives::Edge;
    for edge in [Edge::Left, Edge::Right] {
        let bar = vertical_bar(edge);
        let mut shapes = Vec::new();
        for engine in ["lua", "rhai"] {
            let open = Some(WorkspaceId::special("special:magic"));
            let state = state_with_special_workspaces(open);
            let items = workspace_items(&render_workspace_in_bar(engine, state, &bar));
            assert_vertical_items(&items, &format!("{engine} {edge:?}"));
            shapes.push(
                items
                    .into_iter()
                    .map(|item| (item.0, item.1, item.2))
                    .collect::<Vec<_>>(),
            );
        }
        assert_eq!(shapes[0], shapes[1], "Lua and Rhai differ on {edge:?}");
    }
}

/// A horizontal bar keeps the full special labels.
#[test]
fn test_a_horizontal_bar_keeps_the_full_special_labels() {
    use cranky_module_runtime::ports::BarView;
    use cranky_primitives::{BarName, Edge};
    let bar = BarView::new(BarName::new("top").unwrap(), Edge::Top, 30);
    for engine in ["lua", "rhai"] {
        let tree = render_workspace_in_bar(engine, state_with_special_workspaces(None), &bar);
        let items = workspace_items(&tree);
        let labels: Vec<_> = items.iter().map(|item| item.0.as_str()).collect();
        assert_eq!(labels, ["7", "old", "magic"], "{engine}");
    }
}

/// The shipped stylesheet turns the container into a column in a vertical bar only.
#[test]
fn test_the_workspace_stylesheet_stacks_the_container_only_in_a_vertical_bar() {
    let css = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/styles/workspace.css"
    ));
    let (_, vertical) = css.split_once(".container:vertical").unwrap();
    let rule = vertical.split('}').next().unwrap();
    assert!(rule.contains("flex-direction: column"), "{rule}");
}

/// Workspace 7 and the special workspaces `specials` (id and name), on `DP-1`, with `open` as the
/// special workspace the monitor reports open.
fn state_with_specials(
    specials: &[(cranky_events::state::workspaces::WorkspaceId, &str)],
    open: Option<cranky_events::state::workspaces::WorkspaceId>,
) -> cranky_events::signals::HyprlandState {
    use cranky_events::state::workspaces::{
        Monitor, MonitorName, Workspace, WorkspaceId, WorkspaceName,
    };
    let dp1 = MonitorName::new("DP-1");
    let workspaces = std::iter::once((WorkspaceId::new(7), "7"))
        .chain(specials.iter().map(|(id, name)| (id.clone(), *name)))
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

/// A special workspace whose name has a dot, or nothing after `special:`, gets the same id, label,
/// class list and click in Lua and Rhai: the id holds only `[A-Za-z0-9_-]` and the empty label
/// reads `special`.
#[test]
fn test_workspace_module_builds_the_same_id_and_label_for_odd_special_names_lua_and_rhai() {
    use cranky_events::state::workspaces::WorkspaceId;
    let cases = [
        ("special:my.ws", "my.ws", "ws-special-my-ws"),
        ("special:", "special", "ws-special-"),
    ];
    for (name, label, id) in cases {
        let special = WorkspaceId::special(name);
        for engine in ["lua", "rhai"] {
            let state = state_with_specials(&[(special.clone(), name)], Some(special.clone()));
            let items = workspace_items(&render_workspace(engine, state));
            let item = &items[1];
            assert_eq!(item.0, label, "{engine} {name}");
            assert!(item.1.contains(&format!("\"{id}\"")), "{engine}: {item:?}");
            assert!(item.2.contains("active"), "{engine}: {item:?}");
            let toggle = format!("ToggleSpecial({label:?})");
            assert!(item.3.contains(&toggle), "{engine}: {item:?}");
        }
    }
}

/// A special workspace named with `'`, `"` and `\` toggles that exact name, and a regular one
/// focuses its number, through typed Hyprland actions in Lua and Rhai: no shell string is built.
#[test]
fn test_workspace_module_clicks_send_typed_hyprland_dispatches_lua_and_rhai() {
    use cranky_events::state::workspaces::{HyprlandDispatch, WorkspaceId};
    use cranky_render::vdom::domain::{ClickHandlers, UiAction};
    let name = r#"special:it's "odd" \ one"#;
    let special = WorkspaceId::special(name);
    let click = |dispatch| Some(ClickHandlers::from_single(UiAction::Hyprland(dispatch)));
    for engine in ["lua", "rhai"] {
        let state = state_with_specials(&[(special.clone(), name)], None);
        let bar = render_workspace(engine, state);
        let [regular, odd] = bar.children() else {
            panic!("{engine}: two items expected, got {:?}", bar.children());
        };
        assert_eq!(
            regular.on_click().cloned(),
            click(HyprlandDispatch::FocusWorkspace(7)),
            "{engine}"
        );
        let toggle = HyprlandDispatch::ToggleSpecial(r#"it's "odd" \ one"#.into());
        assert_eq!(odd.on_click().cloned(), click(toggle), "{engine}");
    }
}

/// A special id of -1 is Hyprland's "no workspace": it never makes a special item active, in
/// Lua or Rhai, and the regular workspace stays active.
#[test]
fn test_workspace_module_never_treats_special_id_minus_one_as_open_lua_and_rhai() {
    use cranky_events::state::workspaces::WorkspaceId;
    for engine in ["lua", "rhai"] {
        let state = state_with_specials(
            &[(WorkspaceId::new(-1), "special:none")],
            Some(WorkspaceId::new(-1)),
        );
        let items = workspace_items(&render_workspace(engine, state));
        let active: Vec<_> = items
            .iter()
            .filter(|item| item.2.contains("active"))
            .map(|item| item.0.as_str())
            .collect();
        assert_eq!(active, ["7"], "{engine}: {items:?}");
    }
}

/// A vertical bar shows the whole first character of a special workspace whose name starts with a
/// non-ASCII letter, in Lua and Rhai alike.
#[test]
fn test_a_vertical_bar_shows_a_non_ascii_first_character_lua_and_rhai() {
    use super::vertical_bar_helper_tests::vertical_bar;
    use cranky_events::state::workspaces::WorkspaceId;
    use cranky_primitives::Edge;
    let name = "special:Ñandú";
    let special = WorkspaceId::special(name);
    for engine in ["lua", "rhai"] {
        let state = state_with_specials(&[(special.clone(), name)], Some(special.clone()));
        let bar = vertical_bar(Edge::Left);
        let items = workspace_items(&render_workspace_in_bar(engine, state, &bar));
        assert_eq!(items[1].0, "Ñ", "{engine}: {items:?}");
    }
}

/// A vertical bar has no room for a name, so a named workspace shows its first character, as a
/// special one does; a number stays whole, however many digits it has (#551).
#[test]
fn test_a_vertical_bar_shortens_named_workspaces_and_keeps_numbers_lua_and_rhai() {
    use super::vertical_bar_helper_tests::vertical_bar;
    use cranky_events::state::workspaces::WorkspaceId;
    use cranky_primitives::Edge;
    let named = [(WorkspaceId::new(12), "12"), (WorkspaceId::new(13), "mail")];
    for engine in ["lua", "rhai"] {
        let state = state_with_specials(&named, None);
        let bar = vertical_bar(Edge::Left);
        let items = workspace_items(&render_workspace_in_bar(engine, state, &bar));
        let labels: Vec<_> = items.iter().map(|item| item.0.as_str()).collect();
        assert!(labels.ends_with(&["12", "m"]), "{engine}: {labels:?}");
    }
}

/// Workspaces 1 and 2 on `DP-1` (showing 1), 3 and 4 on `DP-2` (showing 4), with `focused` the
/// monitor the pointer is on.
fn two_monitor_state(focused: &str) -> cranky_events::signals::HyprlandState {
    use cranky_events::state::workspaces::{
        Monitor, MonitorName, Workspace, WorkspaceId, WorkspaceName,
    };
    let dp1 = MonitorName::new("DP-1");
    let dp2 = MonitorName::new("DP-2");
    let workspaces = [(1, &dp1), (2, &dp1), (3, &dp2), (4, &dp2)]
        .into_iter()
        .map(|(number, monitor)| {
            let id = WorkspaceId::new(number);
            let name = WorkspaceName::new(number.to_string());
            (id.clone(), Workspace::new(id, name, Some(monitor.clone())))
        })
        .collect();
    let monitors = [
        (dp1.clone(), Monitor::new(dp1, WorkspaceId::new(1), None)),
        (dp2.clone(), Monitor::new(dp2, WorkspaceId::new(4), None)),
    ]
    .into();
    cranky_events::signals::HyprlandState::new(
        workspaces,
        monitors,
        Some(MonitorName::new(focused)),
    )
}

/// The label of every workspace item the module of `engine` renders on `monitor`, with whether
/// it is `active` and whether it is `focused`.
fn items_on(
    engine: &str,
    monitor: &str,
    state: cranky_events::signals::HyprlandState,
) -> Vec<(String, bool, bool)> {
    let env = get_test_env();
    let mut module = init_builtin(&env, ("workspace", engine), ModuleOptions::default());
    let hub = SignalHub::new(Config::default());
    hub.hyprland_tx().send(state).unwrap();
    module.refresh(&hub, &[SignalKind::Hyprland]);
    let bar = render_on(module.as_ref(), monitor);
    workspace_items(&bar)
        .into_iter()
        .map(|(label, _, classes, _)| {
            let has = |class: &str| classes.contains(&format!("ClassName(\"{class}\")"));
            (label, has("active"), has("focused"))
        })
        .collect()
}

/// Each monitor lists only its own workspaces, and only the active item of the focused monitor
/// has `focused`; the focus follows the monitor the state names.
#[test]
fn test_each_monitor_lists_its_own_workspaces_and_only_the_focused_one_is_focused_lua_and_rhai() {
    let item = |label: &str, active, focused| (label.to_string(), active, focused);
    for engine in ["lua", "rhai"] {
        let on_dp1 = items_on(engine, "DP-1", two_monitor_state("DP-1"));
        let expected = [item("1", true, true), item("2", false, false)];
        assert_eq!(on_dp1, expected, "{engine} DP-1, DP-1 focused");
        let on_dp2 = items_on(engine, "DP-2", two_monitor_state("DP-1"));
        let expected = [item("3", false, false), item("4", true, false)];
        assert_eq!(on_dp2, expected, "{engine} DP-2, DP-1 focused");

        let on_dp1 = items_on(engine, "DP-1", two_monitor_state("DP-2"));
        let expected = [item("1", true, false), item("2", false, false)];
        assert_eq!(on_dp1, expected, "{engine} DP-1, DP-2 focused");
        let on_dp2 = items_on(engine, "DP-2", two_monitor_state("DP-2"));
        let expected = [item("3", false, false), item("4", true, true)];
        assert_eq!(on_dp2, expected, "{engine} DP-2, DP-2 focused");
    }
}

#[test]
fn test_the_tooltip_names_the_workspace_with_its_remark_only_when_remarks_are_on() {
    use cranky_config::domain::{Remarks, Wording};
    let shown = Wording::default();
    for (wording, expected) in [
        (shown, "workspace 7. off you go."),
        (shown.with_remarks(Remarks::Hidden), "workspace 7."),
    ] {
        for engine in ["lua", "rhai"] {
            let env = get_test_env();
            let config = Config::default().with_wording(wording);
            let mut module = find_builtin(&env, "workspace", engine);
            let options = ModuleConfig::new(ModuleName::new("workspace"), ModuleOptions::default())
                .with_engine(EngineSelection::Explicit(EngineId::new(engine)));
            module.init_in_main_bar(&options, &config).unwrap();
            let hub = SignalHub::new(config);
            hub.hyprland_tx()
                .send(state_with_special_workspaces(None))
                .unwrap();
            module.refresh(&hub, &[SignalKind::Hyprland]);
            let tree = render_on(module.as_ref(), "DP-1");
            let tooltip = tree.children()[0].tooltip().expect("a tooltip");
            let mut texts = Vec::new();
            collect_texts(tooltip, &mut texts);
            assert_eq!(texts, [expected], "{engine}");
        }
    }
}
