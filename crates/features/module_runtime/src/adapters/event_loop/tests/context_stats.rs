//! Which stats entry a module context writes into, by the key of its site.
use crate::application::ModuleContext;
use crate::ports::{ModuleHandles, ModuleSenders};
use crate::test_support::{MockDisplaySender, MockLayoutSender, MockSurfaceManager, MockUiSender};
use cranky_config::domain::Config;
use cranky_events::signals::SignalHub;
use cranky_primitives::{BarName, ModuleId, ModuleInstanceId, ModuleKey, ModuleName};
use std::sync::Arc;
use tokio::sync::watch;

type Handles = ModuleHandles<MockLayoutSender, MockDisplaySender, MockUiSender>;

fn handles() -> Handles {
    ModuleHandles::new(
        Arc::new(SignalHub::new(Config::default())),
        Arc::new(MockSurfaceManager),
        ModuleSenders::new(
            Arc::new(MockLayoutSender),
            Arc::new(MockDisplaySender),
            Arc::new(MockUiSender),
        ),
    )
}

fn context(
    handles: &Handles,
    id: u32,
) -> ModuleContext<MockLayoutSender, MockDisplaySender, MockUiSender> {
    let (_layout_tx, layout_rx) = watch::channel(std::collections::HashMap::new());
    ModuleContext::new(ModuleId::new(id), handles.clone(), layout_rx)
}

fn key(bar: &str, name: &str, instance: Option<&str>) -> ModuleKey {
    ModuleKey::new(
        BarName::new(bar).unwrap(),
        ModuleName::new(name),
        instance.map(ModuleInstanceId::new),
    )
}

#[test]
fn two_copies_of_one_name_share_one_entry_whatever_their_instance() {
    let handles = handles();
    let first = context(&handles, 1).with_key(key("main", "clock", None));
    let second = context(&handles, 2).with_key(key("main", "clock", Some("two")));
    assert!(Arc::ptr_eq(first.stats(), second.stats()));
    assert_eq!(handles.stats().entries().len(), 1);
    assert_eq!(
        first.key().map(ModuleKey::to_string),
        Some("main/clock".into())
    );
}

#[test]
fn the_same_name_in_another_bar_is_another_entry() {
    let handles = handles();
    let main = context(&handles, 1).with_key(key("main", "clock", None));
    let dock = context(&handles, 2).with_key(key("dock", "clock", None));
    assert!(!Arc::ptr_eq(main.stats(), dock.stats()));
    assert_eq!(handles.stats().entries().len(), 2);
}

/// A module that exists in the table with zero counters before it has rendered, its age from the
/// spawn.
#[test]
fn a_keyed_context_has_its_entry_before_its_first_render() {
    let handles = handles();
    let keyed = context(&handles, 1).with_key(key("main", "clock", None));
    assert!(keyed.stats().snapshot().is_empty());
    assert_eq!(handles.stats().entries().len(), 1);
}

#[test]
fn a_context_with_no_key_keeps_a_private_entry_that_is_in_no_table() {
    let handles = handles();
    let anonymous = context(&handles, 1);
    assert!(anonymous.key().is_none());
    assert!(handles.stats().entries().is_empty());
    assert!(!Arc::ptr_eq(
        anonymous.stats(),
        context(&handles, 2).stats()
    ));
}
