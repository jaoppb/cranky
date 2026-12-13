//! The connection adapter (`src/shared/dbus/adapters/connection/`) against
//! the private bus, which stands in for both the session and the system bus.

pub mod probe;

/// The case the sandbox runs with an unreachable system bus.
pub(crate) const UNREACHABLE_SYSTEM_BUS_CASE: &str =
    "dbus::connects_with_an_unreachable_system_bus";

use crate::cases::{Case, case};
use crate::support::{Context, Outcome, ensure, ensure_eq, within};
use cranky_dbus::adapters::connection::{Connected, ZbusConnectionAdapter};
use cranky_dbus::domain::{
    BusObject, BusType, DBusSubscription, DBusValue, Destination, Interface, Member,
    NameChangedStream, NameOwnerChanged, Path, PropertyName, QualifiedMember,
};
use cranky_dbus::ports::{DbusConnectionError, DbusConnectionPort};
use probe::{ProbeService, Stray};
use std::collections::HashMap;
use tokio_stream::StreamExt;

pub(crate) fn cases() -> Vec<Case> {
    vec![
        case!(dbus::connects_on_both_bus_addresses),
        case!(dbus::connects_with_an_unreachable_system_bus),
        case!(dbus::lists_an_owned_name),
        case!(dbus::calls_a_method_returning_a_variant),
        case!(dbus::calls_a_method_returning_a_bare_value),
        case!(dbus::reads_all_properties_with_their_types),
        case!(dbus::streams_property_changes),
        case!(dbus::streams_name_owner_changes),
        case!(dbus::streams_a_signal_with_a_variant_body),
        case!(dbus::streams_a_signal_with_a_bare_body),
        case!(dbus::streams_a_signal_with_several_arguments),
        case!(dbus::skips_signals_that_differ_in_path_interface_or_member),
    ]
}

async fn adapter() -> ZbusConnectionAdapter<Connected> {
    ZbusConnectionAdapter::new().connect().await
}

fn probe_destination() -> Destination {
    Destination::new(probe::NAME)
}

fn probe_path() -> Path {
    Path::new(probe::PATH)
}

fn probe_interface() -> Interface {
    Interface::new(probe::INTERFACE)
}

fn probe_object() -> BusObject {
    BusObject::new(BusType::Session, probe_destination(), probe_path())
}

/// Both addresses lead to the same private daemon, so this proves that both
/// connections are made, not that they are told apart.
async fn connects_on_both_bus_addresses() -> Outcome {
    let adapter = adapter().await;
    for bus in [BusType::Session, BusType::System] {
        let names = adapter
            .list_names(bus)
            .await
            .context("list names right after connecting")?;
        ensure(
            || {
                names
                    .iter()
                    .any(|bus_name| bus_name.as_str() == "org.freedesktop.DBus")
            },
            || format!("{bus:?} bus did not list the bus driver"),
        )?;
    }
    Ok(())
}

/// The sandbox points `DBUS_SYSTEM_BUS_ADDRESS` at a socket nobody listens on for this case (see
/// [`UNREACHABLE_SYSTEM_BUS_CASE`]): `connect` still succeeds, the session bus works and every
/// request on the system bus fails with `NotInitialized`.
async fn connects_with_an_unreachable_system_bus() -> Outcome {
    let adapter = adapter().await;
    let names = adapter
        .list_names(BusType::Session)
        .await
        .context("list names on the reachable session bus")?;
    ensure(
        || !names.is_empty(),
        || "the session bus listed no names".to_string(),
    )?;
    let reply = adapter.list_names(BusType::System).await;
    ensure(
        || {
            matches!(
                reply,
                Err(DbusConnectionError::NotInitialized(BusType::System))
            )
        },
        || format!("expected NotInitialized for the unreachable system bus, got {reply:?}"),
    )
}

async fn lists_an_owned_name() -> Outcome {
    let adapter = adapter().await;
    let _probe = ProbeService::start().await?;
    let names = adapter
        .list_names(BusType::Session)
        .await
        .context("list names")?;
    ensure(
        || names.contains(&probe_destination()),
        || format!("{} missing from {names:?}", probe::NAME),
    )
}

async fn call(
    adapter: &ZbusConnectionAdapter<Connected>,
    method: &str,
) -> Result<DBusValue, DbusConnectionError> {
    adapter
        .call_method(
            &probe_object(),
            &QualifiedMember::new(probe_interface(), Member::new(method)),
        )
        .await
}

async fn calls_a_method_returning_a_variant() -> Outcome {
    let adapter = adapter().await;
    let _probe = ProbeService::start().await?;
    let reply = call(&adapter, "Wrapped").await.context("call Wrapped")?;
    ensure_eq(
        "Wrapped reply",
        &reply,
        &DBusValue::String("wrapped reply".to_string()),
    )
}

/// A reply that is not wrapped in a variant is decoded all the same (#41).
async fn calls_a_method_returning_a_bare_value() -> Outcome {
    let adapter = adapter().await;
    let _probe = ProbeService::start().await?;
    let reply = call(&adapter, "Bare").await.context("call Bare")?;
    ensure_eq(
        "Bare reply",
        &reply,
        &DBusValue::String("bare reply".to_string()),
    )
}

async fn reads_all_properties_with_their_types() -> Outcome {
    let adapter = adapter().await;
    let _probe = ProbeService::start().await?;
    let properties = adapter
        .get_all_properties(&probe_object(), &probe_interface())
        .await
        .context("get all properties")?;
    for (name, value) in probe_properties() {
        let actual = properties
            .get(&PropertyName::new(name))
            .context(&format!("the probe has no {name} property"))?;
        ensure_eq(name, actual, &value)?;
    }
    Ok(())
}

/// Every property the probe service starts with, by name.
fn probe_properties() -> [(&'static str, DBusValue); 5] {
    [
        ("Label", DBusValue::String("first".to_string())),
        ("Count", DBusValue::Int(7)),
        ("Enabled", DBusValue::Bool(true)),
        (
            "Tags",
            DBusValue::Array(vec![
                DBusValue::String("one".to_string()),
                DBusValue::String("two".to_string()),
            ]),
        ),
        (
            "Limits",
            DBusValue::Dict(HashMap::from([("max".to_string(), DBusValue::Int(9))])),
        ),
    ]
}

async fn streams_property_changes() -> Outcome {
    let adapter = adapter().await;
    let probe = ProbeService::start().await?;
    let mut updates = adapter
        .subscribe_properties_changed(&probe_object())
        .await
        .context("subscribe to property changes")?;
    probe.relabel("second").await?;
    let (interface, changed) = within("a PropertiesChanged signal", updates.next())
        .await?
        .context("the property stream ended")?;
    ensure_eq("changed interface", &interface, &probe_interface())?;
    let label = changed
        .get(&PropertyName::new("Label"))
        .context("the change does not carry Label")?;
    ensure_eq("Label", label, &DBusValue::String("second".to_string()))
}

/// The next change of the probe's name; other names come and go around it.
async fn next_probe_change(
    what: &str,
    changes: &mut NameChangedStream,
) -> Outcome<NameOwnerChanged> {
    within(what, probe_change_in(changes))
        .await?
        .context("the name stream ended")
}

/// The next change of the probe's name on `changes`, or none once it ends.
async fn probe_change_in(changes: &mut NameChangedStream) -> Option<NameOwnerChanged> {
    while let Some(change) = changes.next().await {
        if change.name() == &probe_destination() {
            return Some(change);
        }
    }
    None
}

async fn streams_name_owner_changes() -> Outcome {
    let adapter = adapter().await;
    let mut changes = adapter
        .subscribe_name_changes(BusType::Session)
        .await
        .context("subscribe to name changes")?;
    let probe = ProbeService::start().await?;
    let appeared = next_probe_change("the probe name to appear", &mut changes).await?;
    ensure(
        || appeared.is_new(),
        || format!("expected the name to be new, got {appeared:?}"),
    )?;

    drop(probe);
    let vanished = next_probe_change("the probe name to vanish", &mut changes).await?;
    ensure(
        || vanished.is_gone(),
        || format!("expected the name to be gone, got {vanished:?}"),
    )
}

/// The probe's `Pinged` signal, narrowed by sender, path, interface and member.
fn pinged_subscription() -> DBusSubscription {
    DBusSubscription::new(BusType::Session)
        .with_destination(Some(probe_destination()))
        .with_path(Some(probe_path()))
        .with_interface(Some(probe_interface()))
        .with_member(Some(Member::new("Pinged")))
}

/// A body that is a single variant arrives as the value it wraps.
async fn streams_a_signal_with_a_variant_body() -> Outcome {
    let adapter = adapter().await;
    let probe = ProbeService::start().await?;
    let mut signals = adapter
        .subscribe_signal(pinged_subscription())
        .await
        .context("subscribe to Pinged")?;
    probe.ping("hello").await?;
    let (path, member, body) = within("the Pinged signal", signals.next())
        .await?
        .context("the signal stream ended")?;
    ensure_eq("signal path", &path, &probe_path())?;
    ensure_eq("signal member", &member, &Member::new("Pinged"))?;
    ensure_eq(
        "signal body",
        &body,
        &DBusValue::String("hello".to_string()),
    )
}

/// A body that is not wrapped in a variant arrives all the same (#41).
async fn streams_a_signal_with_a_bare_body() -> Outcome {
    let adapter = adapter().await;
    let probe = ProbeService::start().await?;
    let mut signals = adapter
        .subscribe_signal(pinged_subscription())
        .await
        .context("subscribe to Pinged")?;
    probe.ping_bare("bare").await?;
    let (_, _, body) = within("the Pinged signal", signals.next())
        .await?
        .context("the signal stream ended")?;
    ensure_eq("bare body", &body, &DBusValue::String("bare".to_string()))
}

/// A body of several arguments arrives as an array of them, in order.
async fn streams_a_signal_with_several_arguments() -> Outcome {
    let adapter = adapter().await;
    let probe = ProbeService::start().await?;
    let mut signals = adapter
        .subscribe_signal(pinged_subscription())
        .await
        .context("subscribe to Pinged")?;
    probe.ping_pair("first", 2).await?;
    let (_, _, body) = within("the Pinged signal", signals.next())
        .await?
        .context("the signal stream ended")?;
    ensure_eq(
        "several arguments",
        &body,
        &DBusValue::Array(vec![
            DBusValue::String("first".to_string()),
            DBusValue::Int(2),
        ]),
    )
}

/// Each part of the subscription narrows what it receives: the probe first
/// sends signals that differ from `Pinged` in only the member, the interface
/// or the path, then `Pinged` itself. The bus keeps one sender's signals in
/// order, so `Pinged` arriving first means none of the others was delivered.
async fn skips_signals_that_differ_in_path_interface_or_member() -> Outcome {
    let adapter = adapter().await;
    let probe = ProbeService::start().await?;
    let mut signals = adapter
        .subscribe_signal(pinged_subscription())
        .await
        .context("subscribe to Pinged")?;
    for stray in [Stray::Member, Stray::Interface, Stray::Path] {
        probe.emit_stray(stray).await?;
    }
    probe.ping("hello").await?;
    let (_, _, body) = within("the Pinged signal", signals.next())
        .await?
        .context("the signal stream ended")?;
    ensure_eq(
        "first signal body",
        &body,
        &DBusValue::String("hello".to_string()),
    )
}
