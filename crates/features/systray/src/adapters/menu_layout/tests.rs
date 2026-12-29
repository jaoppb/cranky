use super::{IconSource, ParsedEntry, parse_layout, without_access_keys};
use cranky_events::state::systray::{CheckState, Enablement, EntryKind, Toggle};
use cranky_test_utils::capture_logs;
use std::collections::HashMap;
use zbus::{OwnedVariant, Variant};

/// A node as `GetLayout` sends it, wrapped in its variant.
fn node(
    id: i32,
    props: Vec<(&str, Variant<'static>)>,
    children: Vec<OwnedVariant>,
) -> OwnedVariant {
    let props: HashMap<String, OwnedVariant> = props
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.try_into().unwrap()))
        .collect();
    Variant::from((id, props, children)).try_into().unwrap()
}

fn leaf(id: i32) -> OwnedVariant {
    node(id, Vec::new(), Vec::new())
}

fn leaves(count: i32) -> Vec<OwnedVariant> {
    (0..count).map(leaf).collect()
}

fn submenu(id: i32, children: Vec<OwnedVariant>) -> OwnedVariant {
    let display = vec![("children-display", Variant::from("submenu"))];
    node(id, display, children)
}

/// The entries read, and what was logged while reading them.
fn read(children: &[OwnedVariant]) -> (Vec<ParsedEntry>, String) {
    let mut parsed = Vec::new();
    let logs = capture_logs(|| parsed = parse_layout(children));
    (parsed, logs)
}

/// The one entry read from `props`.
fn only(props: Vec<(&str, Variant<'static>)>) -> ParsedEntry {
    let (mut parsed, _) = read(&[node(3, props, Vec::new())]);
    assert_eq!(parsed.len(), 1);
    parsed.remove(0)
}

#[test]
fn test_every_property_lands_in_its_field() {
    let read = only(vec![
        ("label", Variant::from("_Open")),
        ("enabled", Variant::from(false)),
        ("toggle-type", Variant::from("checkmark")),
        ("toggle-state", Variant::from(1_i32)),
        ("icon-name", Variant::from("folder")),
        ("icon-data", Variant::from(vec![1_u8, 2, 3])),
    ]);
    let entry = &read.entry;
    assert_eq!((entry.id().get(), entry.label()), (3, "Open"));
    assert_eq!(entry.kind(), EntryKind::Entry);
    assert_eq!(entry.enabled(), Enablement::Disabled);
    assert_eq!(entry.toggle(), Some(Toggle::Check));
    assert_eq!(entry.checked(), CheckState::Checked);
    let icon = IconSource {
        data: Some(vec![1, 2, 3]),
        name: Some("folder".into()),
    };
    assert_eq!(read.icon, icon);
    assert!(read.children.is_none());
}

#[test]
fn test_missing_and_mistyped_properties_take_their_defaults() {
    let read = only(vec![
        ("label", Variant::from(5_u32)),
        ("enabled", Variant::from("no")),
        ("toggle-type", Variant::from("dial")),
        ("toggle-state", Variant::from(true)),
    ]);
    let entry = &read.entry;
    assert_eq!(entry.label(), "");
    assert_eq!(entry.enabled(), Enablement::Enabled);
    assert_eq!(entry.toggle(), None);
    assert_eq!(entry.checked(), CheckState::Unchecked);
    assert_eq!(read.icon, IconSource::default());
}

#[test]
fn test_radio_and_separator_are_told_apart() {
    let radio = only(vec![("toggle-type", Variant::from("radio"))]);
    assert_eq!(radio.entry.toggle(), Some(Toggle::Radio));
    let gap = only(vec![("type", Variant::from("separator"))]);
    assert_eq!(gap.entry.kind(), EntryKind::Separator);
}

#[test]
fn test_an_invisible_entry_is_absent() {
    let hidden = node(1, vec![("visible", Variant::from(false))], Vec::new());
    let (parsed, _) = read(&[hidden, leaf(2)]);
    let ids: Vec<_> = parsed.iter().map(|read| read.entry.id().get()).collect();
    assert_eq!(ids, [2]);
}

#[test]
fn test_a_submenu_holds_its_entries_even_while_empty() {
    let (parsed, _) = read(&[submenu(1, vec![leaf(2)]), submenu(3, Vec::new()), leaf(4)]);
    let sizes: Vec<_> = parsed
        .iter()
        .map(|read| read.children.as_ref().map(Vec::len))
        .collect();
    assert_eq!(sizes, [Some(1), Some(0), None]);
}

#[test]
fn test_access_keys_are_removed_and_a_doubled_underscore_stays() {
    assert_eq!(without_access_keys("_File"), "File");
    assert_eq!(without_access_keys("a__b"), "a_b");
    assert_eq!(without_access_keys("x___y_"), "x_y");
}

/// The number of levels of the first chain of `parsed`.
fn levels(parsed: &[ParsedEntry]) -> usize {
    parsed.first().map_or(0, |read| {
        levels(read.children.as_deref().unwrap_or_default()).saturating_add(1)
    })
}

/// `depth` levels of one entry each.
fn chain(depth: i32) -> OwnedVariant {
    if depth == 1 {
        return leaf(depth);
    }
    submenu(depth, vec![chain(depth.saturating_sub(1))])
}

fn warnings(logs: &str) -> usize {
    logs.matches("Tray menu cut").count()
}

#[test]
fn test_the_ninth_level_is_dropped() {
    let (kept, logs) = read(&[chain(8)]);
    assert_eq!((levels(&kept), warnings(&logs)), (8, 0));
    let (cut, logs) = read(&[chain(9)]);
    assert_eq!((levels(&cut), warnings(&logs)), (8, 1));
}

#[test]
fn test_the_257th_entry_of_a_level_is_dropped_and_logged_once() {
    let (kept, logs) = read(&leaves(256));
    assert_eq!((kept.len(), warnings(&logs)), (256, 0));
    let (cut, logs) = read(&leaves(258));
    assert_eq!((cut.len(), warnings(&logs)), (256, 1));
}

fn count(parsed: &[ParsedEntry]) -> usize {
    let below = |read: &ParsedEntry| read.children.as_deref().map_or(0, count);
    parsed
        .iter()
        .map(|read| below(read).saturating_add(1))
        .sum()
}

#[test]
fn test_the_2049th_entry_of_a_menu_is_dropped() {
    // Eight submenus of 255 entries are 2048 entries in all.
    let full = || {
        (0..8)
            .map(|id| submenu(id, leaves(255)))
            .collect::<Vec<_>>()
    };
    let (kept, logs) = read(&full());
    assert_eq!((count(&kept), warnings(&logs)), (2048, 0));
    let mut over = full();
    over.push(leaf(9));
    let (cut, logs) = read(&over);
    assert_eq!((count(&cut), warnings(&logs)), (2048, 1));
}

#[test]
fn test_a_label_is_cut_at_256_characters() {
    let label = |length| vec![("label", Variant::from("é".repeat(length)))];
    let (kept, logs) = read(&[node(1, label(256), Vec::new())]);
    assert_eq!(kept[0].entry.label().chars().count(), 256);
    assert_eq!(warnings(&logs), 0);
    let (cut, logs) = read(&[node(1, label(257), Vec::new())]);
    assert_eq!(cut[0].entry.label().chars().count(), 256);
    assert_eq!(warnings(&logs), 1);
}

#[test]
fn test_icon_data_over_a_mebibyte_is_dropped() {
    let icon = |length| vec![("icon-data", Variant::from(vec![0_u8; length]))];
    let (kept, logs) = read(&[node(1, icon(1024 * 1024), Vec::new())]);
    assert_eq!(kept[0].icon.data.as_ref().map(Vec::len), Some(1024 * 1024));
    assert_eq!(warnings(&logs), 0);
    let (cut, logs) = read(&[node(1, icon(1024 * 1024 + 1), Vec::new())]);
    assert_eq!(cut[0].icon.data, None);
    assert_eq!(warnings(&logs), 1);
}
