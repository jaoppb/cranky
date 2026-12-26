//! Tests of the layout of the `metrics_popup` dashboard: its four cards, the per-core grid, the
//! cut of long mount paths and process names, and the temperature levels, each one run against
//! both the Lua and the Rhai script so the two stay mirrored.

use super::metrics_popup_module_tests::{ENGINES, busy_state, module_with, state_with};
use super::tests::render_on;
use cranky_events::state::metrics::MetricsState;
use cranky_render::vdom::domain::{NodeTag, VNode, VNodeKind};

/// The tree the dashboard of `engine` renders for `state`.
fn tree(engine: &str, state: MetricsState) -> VNode {
    render_on(module_with("metrics_popup", engine, state).as_ref(), "DP-1")
}

/// The classes of `node`, space-separated.
fn classes(node: &VNode) -> String {
    node.class_names().map_or_default(|list| {
        list.iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// The tag, classes and texts of `node` and its children, so two trees compare in full.
fn shape(node: &VNode) -> String {
    let text = match node.kind() {
        VNodeKind::Text { text } => text.as_str().to_string(),
        _ => String::new(),
    };
    let kids: Vec<_> = node.children().iter().map(shape).collect();
    format!("{:?}.{}.{text}{kids:?}", node.tag(), classes(node))
}

/// The first node under `node`, itself included, that `matches`.
fn find<'a>(node: &'a VNode, matches: &dyn Fn(&VNode) -> bool) -> Option<&'a VNode> {
    if matches(node) {
        return Some(node);
    }
    node.children()
        .iter()
        .find_map(|child| find(child, matches))
}

/// The classes of the text node that reads `text`.
fn classes_of_text(root: &VNode, text: &str) -> String {
    let node = find(
        root,
        &|node| matches!(node.kind(), VNodeKind::Text { text: shown } if shown.as_str() == text),
    );
    classes(node.unwrap_or_else(|| panic!("a text {text:?}")))
}

/// The first texts of the cards of the dashboard, which are their titles.
fn card_titles(root: &VNode) -> Vec<String> {
    root.children()
        .iter()
        .map(|card| {
            assert_eq!(classes(card), "card banded");
            let mut texts = Vec::new();
            super::tests::collect_texts(card, &mut texts);
            texts.first().cloned().unwrap_or_default()
        })
        .collect()
}

#[test]
fn test_the_dashboard_is_a_grid_of_four_cards_alike_in_lua_and_rhai() {
    let lua = tree("lua", busy_state("cpu"));
    assert_eq!(lua.tag(), NodeTag::Grid);
    assert_eq!(classes(&lua), "root frame");
    assert_eq!(card_titles(&lua), ["CPU", "MEMORY", "PROCESSES", "NETWORK"]);
    assert_eq!(shape(&lua), shape(&tree("rhai", busy_state("cpu"))));
}

/// The classes of the per-core grid for a machine of `cores` cores.
fn core_grid_classes(engine: &str, cores: usize) -> String {
    let state = state_with(&serde_json::json!({ "per_core": vec![10.0; cores] }));
    let root = tree(engine, state);
    let grid = find(&root, &|node| {
        node.tag() == NodeTag::Grid && classes(node).starts_with("cores")
    });
    let grid = grid.unwrap_or_else(|| panic!("{engine}: a core grid"));
    assert_eq!(grid.children().len(), cores, "{engine}");
    classes(grid)
}

#[test]
fn test_more_than_sixteen_cores_take_the_wide_grid_lua_and_rhai() {
    for engine in ENGINES {
        assert_eq!(core_grid_classes(engine, 16), "cores", "{engine}");
        assert_eq!(core_grid_classes(engine, 17), "cores wide", "{engine}");
    }
}

#[test]
fn test_cards_without_data_are_left_out_lua_and_rhai() {
    for engine in ENGINES {
        let state = state_with(&serde_json::json!({ "config": { "cpu": "disabled" } }));
        let root = tree(engine, state);
        assert_eq!(card_titles(&root), ["MEMORY", "PROCESSES"], "{engine}");
    }
}

/// What the dashboard of `engine` shows for each mount path of `mounts`.
fn shown_mounts(engine: &str, mounts: &[&str]) -> Vec<String> {
    let disks: Vec<_> = mounts
        .iter()
        .map(|mount| {
            serde_json::json!({ "name": "sda", "mount_point": mount, "total_bytes": 100,
                                "available_bytes": 50, "used_bytes": 50 })
        })
        .collect();
    let root = tree(engine, state_with(&serde_json::json!({ "disks": disks })));
    let mut texts = Vec::new();
    super::tests::collect_texts(&root, &mut texts);
    texts
        .iter()
        .skip_while(|text| *text != "DISKS")
        .skip(1)
        .step_by(2)
        .take(mounts.len())
        .cloned()
        .collect()
}

#[test]
fn test_long_mount_paths_are_cut_from_the_front_by_characters_lua_and_rhai() {
    let mounts = [
        "/",
        "/home/jao/mnt1",
        "/var/cache/pacman/pkg",
        "/home/jao/mnt/jao-A72",
        "/media/ünïcödé-dïsk-nämé",
        "/mnt/a very long dir/ my disk",
    ];
    let expected = [
        "/",
        "/home/jao/mnt1",
        "…/pacman/pkg",
        "…/mnt/jao-A72",
        "…ödé-dïsk-nämé",
        "…/my disk",
    ];
    for engine in ENGINES {
        assert_eq!(shown_mounts(engine, &mounts), expected, "{engine}");
    }
}

/// What the dashboard of `engine` shows for each process name of `names`.
fn shown_names(engine: &str, names: &[&str]) -> Vec<String> {
    let processes: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(pid, name)| serde_json::json!({ "pid": pid, "name": name, "cpu": 1.0, "memory_bytes": 1 }))
        .collect();
    let state =
        state_with(&serde_json::json!({ "processes": { "by_cpu": processes, "by_memory": [] } }));
    let root = tree(engine, state);
    let body = find(&root, &|node| classes(node) == "body processes").expect("the processes");
    let rows = body
        .children()
        .iter()
        .filter(|row| classes(row) == "process");
    rows.map(|row| {
        let VNodeKind::Text { text } = row.children()[1].kind() else {
            panic!("a name text");
        };
        text.as_str().to_string()
    })
    .collect()
}

#[test]
fn test_long_process_names_are_cut_by_characters_lua_and_rhai() {
    let names = [
        "abcdefghijklmnop",
        "chromium-browser-renderer",
        "Isolated Web Content",
        "Isolated Web    Content",
        "Ünïcödé-prözéss-nämé",
    ];
    let expected = [
        "abcdefghijklmnop",
        "chromium-browse…",
        "Isolated Web Co…",
        "Isolated Web…",
        "Ünïcödé-prözéss…",
    ];
    for engine in ENGINES {
        assert_eq!(shown_names(engine, &names), expected, "{engine}");
    }
}

/// The classes of the key of a sensor at `degrees` in the unit `unit`.
fn sensor_class(engine: &str, degrees: f64, unit: &str) -> String {
    let state = state_with(&serde_json::json!({
        "sensors": [{ "label": "k10temp", "temperature": degrees }],
        "config": { "temperature": unit },
    }));
    classes_of_text(&tree(engine, state), "k10temp")
}

/// The classes of the keys of sensors at `levels` in `unit`, in the order of `levels`.
fn sensor_classes(engine: &str, levels: [f64; 3], unit: &str) -> Vec<String> {
    levels
        .iter()
        .map(|degrees| sensor_class(engine, *degrees, unit))
        .collect()
}

#[test]
fn test_hot_sensors_are_marked_warning_then_critical_lua_and_rhai() {
    let expected = ["label key", "label key warning", "label key critical"];
    for engine in ENGINES {
        let celsius = sensor_classes(engine, [69.9, 75.0, 90.0], "celsius");
        assert_eq!(celsius, expected, "{engine}");
        let fahrenheit = sensor_classes(engine, [150.0, 160.0, 190.0], "fahrenheit");
        assert_eq!(fahrenheit, expected, "{engine}");
    }
}

/// The classes of the label and the bar of the RAM row with `used` of 100 bytes used.
fn ram_classes(engine: &str, used: u64) -> (String, String) {
    let state = state_with(&serde_json::json!({ "memory_used": used, "memory_total": 100 }));
    let root = tree(engine, state);
    let body = find(&root, &|node| classes(node) == "body memory").expect("the memory");
    let row = body.children().first().expect("the RAM row");
    (classes(&row.children()[0]), classes(&row.children()[1]))
}

#[test]
fn test_a_level_marks_the_label_as_it_does_the_bar_lua_and_rhai() {
    for engine in ENGINES {
        for (used, level) in [(49, ""), (50, " warning"), (80, " critical")] {
            let expected = (format!("label{level}"), format!("progress{level}"));
            assert_eq!(ram_classes(engine, used), expected, "{engine} {used}");
        }
    }
}

/// The classes of the body of the disks with one disk mounted on `mount`.
fn disks_classes(engine: &str, mount: &str) -> String {
    let disk = serde_json::json!({ "name": "sda", "mount_point": mount, "total_bytes": 100,
                                   "available_bytes": 50, "used_bytes": 50 });
    let root = tree(engine, state_with(&serde_json::json!({ "disks": [disk] })));
    let body = find(&root, &|node| classes(node).starts_with("body disks")).expect("the disks");
    classes(body)
}

#[test]
fn test_a_mount_past_six_characters_widens_the_disk_labels_lua_and_rhai() {
    for engine in ENGINES {
        assert_eq!(disks_classes(engine, "/home1"), "body disks", "{engine}");
        assert_eq!(
            disks_classes(engine, "/home12"),
            "body disks long",
            "{engine}"
        );
    }
}
