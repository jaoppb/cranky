use super::{Activation, OpenMenu, Submenu};
use cranky_events::state::systray::{
    CheckState, Enablement, EntryKind, MenuEntry, MenuEntryId, Toggle,
};

const fn id(number: i32) -> MenuEntryId {
    MenuEntryId::new(number)
}

fn entry(number: i32) -> MenuEntry {
    MenuEntry::new(id(number), "entry")
}

fn submenu(number: i32, children: Vec<MenuEntry>) -> MenuEntry {
    entry(number).with_children(Some(children))
}

/// 1 plain, 2 check, 3 radio, 4 disabled, 5 separator, 6 > (7 > (8), 9), 10 > (), 11 disabled
/// submenu.
fn entries() -> Vec<MenuEntry> {
    vec![
        entry(1),
        entry(2).with_toggle(Some(Toggle::Check), CheckState::Unchecked),
        entry(3).with_toggle(Some(Toggle::Radio), CheckState::Checked),
        entry(4).with_enabled(Enablement::Disabled),
        entry(5).with_kind(EntryKind::Separator),
        submenu(6, vec![submenu(7, vec![entry(8)]), entry(9)]),
        submenu(10, Vec::new()),
        submenu(11, Vec::new()).with_enabled(Enablement::Disabled),
    ]
}

fn menu() -> OpenMenu {
    let mut menu = OpenMenu::default();
    menu.replace(entries());
    menu
}

#[test]
fn test_activate_closes_except_on_a_mark_and_ignores_what_cannot_be_chosen() {
    let menu = menu();
    let outcomes = [1, 2, 3, 4, 5, 6, 99, 8].map(|number| menu.activate(id(number)));
    let expected = [
        Activation::Closes,
        Activation::Stays,
        Activation::Stays,
        Activation::Ignored,
        Activation::Ignored,
        Activation::Ignored,
        Activation::Ignored,
        Activation::Closes,
    ];
    assert_eq!(outcomes, expected);
}

#[test]
fn test_open_builds_switches_and_closes_the_chain() {
    let mut menu = menu();
    assert_eq!(menu.open_submenu(id(6)), Submenu::Opened);
    assert_eq!(menu.open_submenu(id(7)), Submenu::Opened);
    assert_eq!(menu.open(), [id(6), id(7)]);
}

#[test]
fn test_open_on_an_ancestor_or_the_innermost_closes_levels() {
    let mut menu = menu();
    let _ = menu.open_submenu(id(7));
    // An ancestor closes what is under it; the innermost closes itself.
    // An ancestor closes what is under it; the innermost closes itself.
    assert_eq!(menu.open_submenu(id(6)), Submenu::Opened);
    assert_eq!(menu.open(), [id(6)]);
    assert_eq!(menu.open_submenu(id(10)), Submenu::Opened);
    assert_eq!(menu.open(), [id(10)]);
    assert_eq!(menu.open_submenu(id(10)), Submenu::Closed);
    assert_eq!(menu.open(), []);
}

#[test]
fn test_open_ignores_what_has_no_submenu_to_open() {
    let mut menu = menu();
    for number in [1, 4, 5, 11, 99] {
        assert_eq!(menu.open_submenu(id(number)), Submenu::Ignored, "{number}");
    }
    assert_eq!(menu.open(), []);
}

#[test]
fn test_an_update_cuts_the_chain_where_an_entry_is_gone() {
    let mut menu = menu();
    let _ = menu.open_submenu(id(7));
    assert_eq!(menu.open(), [id(6), id(7)]);
    menu.replace(vec![submenu(6, vec![entry(9)])]);
    assert_eq!(menu.open(), [id(6)]);
    menu.replace(vec![entry(6)]);
    assert_eq!(menu.open(), []);
}
