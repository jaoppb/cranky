#[cfg(test)]
use crate::geometry::Size;
use crate::{
    BarName, ChildSizesMap, DynamicValue, ModuleInstanceId, ModuleKey, ModuleName, ModuleOptions,
    ScriptWorkspaceId,
};
use std::collections::HashMap;

#[test]
fn test_dynamic_value_and_module_options() {
    let mut map = HashMap::new();
    map.insert("string_key".to_string(), DynamicValue::from("hello"));
    map.insert("bool_key".to_string(), DynamicValue::from(true));
    map.insert("num_key".to_string(), DynamicValue::from(42.0));
    map.insert(
        "arr_key".to_string(),
        DynamicValue::from(vec![DynamicValue::from("item1")]),
    );

    let options = ModuleOptions::new(map);
    assert_eq!(options.get("string_key").unwrap().as_str(), Some("hello"));
    assert_eq!(options.get("bool_key"), Some(&DynamicValue::Bool(true)));
    assert_eq!(options.get("num_key"), Some(&DynamicValue::Number(42.0)));
    assert_eq!(
        options.get("arr_key"),
        Some(&DynamicValue::from(vec![DynamicValue::from("item1")]))
    );
    assert!(!options.is_empty());
}

fn key(bar: &str, name: &str, instance: Option<&str>) -> ModuleKey {
    ModuleKey::new(
        BarName::new(bar).unwrap(),
        ModuleName::new(name),
        instance.map(ModuleInstanceId::new),
    )
}

#[test]
fn test_module_key_and_child_sizes() {
    let key1 = key("main", "workspace", Some("ws1"));
    let key2 = ModuleKey::from_name(BarName::main(), "clock");

    assert_eq!(key1.to_string(), "main/workspace:ws1");
    assert_eq!(key2.to_string(), "main/clock");

    let mut sizes = ChildSizesMap::new();
    sizes.insert(key1.clone(), Size::new(100, 30));
    sizes.insert(key2.clone(), Size::new(80, 25));

    assert_eq!(sizes.get_by_key_or_bare(&key2), Some(&Size::new(80, 25)));
    assert_eq!(sizes.get_by_key_or_bare(&key1), Some(&Size::new(100, 30)));
}

#[test]
fn test_keys_of_the_same_module_in_two_bars_differ() {
    let top = key("top", "clock", None);
    let side = key("side", "clock", None);
    assert_ne!(top, side);

    let mut sizes = ChildSizesMap::new();
    sizes.insert(top.clone(), Size::new(80, 25));
    assert_eq!(sizes.get_by_key_or_bare(&side), None);
    assert_eq!(sizes.get_by_key_or_bare(&top), Some(&Size::new(80, 25)));
}

#[test]
fn test_child_sizes_fall_back_to_the_name_only_key_for_an_unknown_instance() {
    let mut sizes = ChildSizesMap::new();
    sizes.insert(key("main", "clock", None), Size::new(80, 25));

    assert_eq!(
        sizes.get_by_key_or_bare(&key("main", "clock", Some("other"))),
        Some(&Size::new(80, 25))
    );
    assert_eq!(
        sizes.get_by_key_or_bare(&key("main", "battery", Some("b1"))),
        None
    );
    assert_eq!(
        sizes.get_by_key_or_bare(&key("side", "clock", Some("other"))),
        None,
        "the fallback stays inside the bar"
    );
}

#[test]
fn test_child_sizes_never_fall_back_from_a_name_only_lookup() {
    let mut sizes = ChildSizesMap::new();
    sizes.insert(key("main", "workspace", Some("ws1")), Size::new(100, 30));

    assert_eq!(
        sizes.get_by_key_or_bare(&key("main", "workspace", None)),
        None
    );
}

#[test]
fn test_script_monitor_info_builder() {
    let id = crate::MonitorId::new("DP-2");
    let info = crate::ScriptMonitorInfo::from_id(&id)
        .with_name("DisplayPort-2".to_string())
        .with_size(Size::new(2560, 1440))
        .with_scale(crate::Scale::new(2.0))
        .with_focused(crate::MonitorFocus::Focused)
        .with_workspaces(Some(3), Some(ScriptWorkspaceId::Number(4)));

    assert_eq!(info.id(), &id);
    assert_eq!(info.name(), "DisplayPort-2");
    assert_eq!(info.size(), Some(Size::new(2560, 1440)));
    assert_eq!(info.scale(), crate::Scale::new(2.0));
    assert!(info.is_focused());
    assert_eq!(info.active_workspace_id(), Some(3));
    assert_eq!(
        info.special_workspace_id(),
        Some(&ScriptWorkspaceId::Number(4))
    );
}

#[test]
fn test_script_monitor_info_serializes_focus_as_a_bool() {
    let id = crate::MonitorId::new("DP-2");
    let info = crate::ScriptMonitorInfo::from_id(&id).with_focused(crate::MonitorFocus::Focused);
    let value = serde_json::to_value(&info).unwrap();
    assert_eq!(value["is_focused"], serde_json::Value::Bool(true));
    let back: crate::ScriptMonitorInfo = serde_json::from_value(value).unwrap();
    assert_eq!(back, info);
    let unfocused = crate::ScriptMonitorInfo::from_id(&id);
    let value = serde_json::to_value(&unfocused).unwrap();
    assert_eq!(value["is_focused"], serde_json::Value::Bool(false));
}

#[test]
fn test_script_monitor_info_display_name_is_its_name_or_else_its_id() {
    let id = crate::MonitorId::new("DP-2");
    let base = crate::ScriptMonitorInfo::from_id(&id);
    let named = base.clone().with_name("DisplayPort-2".to_string());
    assert_eq!(named.display_name(), "DisplayPort-2");
    assert_eq!(base.with_name(String::new()).display_name(), "DP-2");
}

#[test]
fn a_module_key_prints_and_compares_its_variant() {
    use crate::ContentVariant;
    let plain = key("main", "clock", None);
    let ruled = plain.clone().in_variant(ContentVariant::new(vec![1]));
    let both = key("main", "clock", Some("left")).in_variant(ContentVariant::new(vec![0, 2]));

    assert_eq!(ruled.to_string(), "main[2]/clock");
    assert_eq!(both.to_string(), "main[1,3]/clock:left");
    assert_eq!(plain.to_string(), "main/clock");
    assert_ne!(plain, ruled);
    assert_eq!(both.without_instance().variant(), both.variant());
}
