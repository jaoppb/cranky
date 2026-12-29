//! What both engines read from, and publish to, a script.
//!
//! They read the signals named by a string in its `metadata()`, the bus a `DBus` subscription
//! names and the style sheet a module falls back to, and publish the `signals.time` table.
use cranky_config::domain::Visibility;
use cranky_dbus::domain::{BusType, DBusSubscription, Destination, Interface, Member, Path};
use cranky_events::signals::{BarStatesMap, SignalKind};
use cranky_module_runtime::ports::DeprecatedName;
use cranky_render::styling::domain::StyleSheetName;
use cranky_time::LocalTime;
use std::collections::BTreeMap;

/// The signal a subscription string names; `DBus` is subscribed with a table, never a name.
pub(in crate::adapters) fn signal_kind_named(name: &str) -> Option<SignalKind> {
    match name {
        "time" => Some(SignalKind::Time),
        "hyprland" => Some(SignalKind::Hyprland),
        "systray" => Some(SignalKind::Systray),
        "systray_menu" => Some(SignalKind::SystrayMenu),
        "metrics" | "processes" => Some(SignalKind::Metrics),
        "mpris" => Some(SignalKind::Mpris),
        "battery" => Some(SignalKind::Battery),
        "brightness" => Some(SignalKind::Brightness),
        "audio" => Some(SignalKind::Audio),
        "notifications" => Some(SignalKind::Notifications),
        "surfaces" | "bars" => Some(SignalKind::Bars),
        _ => None,
    }
}

/// The bus a `DBus` subscription names: the system bus for `"system"`, else the session bus.
pub(in crate::adapters) fn bus_type_named(name: Option<&str>) -> BusType {
    if name == Some("system") {
        BusType::System
    } else {
        BusType::Session
    }
}

/// The `DBus` subscription a script table describes, read through `field`, if its `type` is
/// `"dbus"`; `field` gives a table field as a string, when it is one.
pub(in crate::adapters) fn dbus_subscription_from(
    field: impl Fn(&str) -> Option<String>,
) -> Option<DBusSubscription> {
    if field("type").as_deref() != Some("dbus") {
        return None;
    }
    let bus = bus_type_named(field("bus").as_deref());
    Some(
        DBusSubscription::new(bus)
            .with_destination(field("destination").map(Destination::new))
            .with_path(field("path").map(Path::new))
            .with_interface(field("interface").map(Interface::new))
            .with_member(field("member").map(Member::new)),
    )
}

/// What a script's `metadata()` subscribes to: the signals it names, and the `DBus` ones it
/// describes (each of which also subscribes to the `DBus` signal).
#[derive(Debug, Default)]
pub(in crate::adapters) struct SubscriptionSet {
    signals: Vec<SignalKind>,
    dbus: Vec<DBusSubscription>,
    deprecated: Option<DeprecatedName>,
}

impl SubscriptionSet {
    /// Subscribes to the signal `name` names; an unknown name is ignored.
    pub(in crate::adapters) fn add_named(&mut self, name: &str) {
        self.signals.extend(signal_kind_named(name));
        if name == "bars" {
            self.deprecated = Some(DeprecatedName::Subscription);
        }
    }

    /// The deprecated spelling a signal was named by, if one was.
    pub(in crate::adapters) const fn deprecated(&self) -> Option<DeprecatedName> {
        self.deprecated
    }

    /// Subscribes to `subscription`, and to the `DBus` signal.
    pub(in crate::adapters) fn add_dbus(&mut self, subscription: DBusSubscription) {
        self.signals.push(SignalKind::DBus);
        self.dbus.push(subscription);
    }

    /// Subscribes to the signal `name` names when there is a name.
    pub(in crate::adapters) fn extend_named(&mut self, name: Option<&str>) {
        if let Some(name) = name {
            self.add_named(name);
        }
    }

    /// Subscribes to `subscription` when there is one.
    pub(in crate::adapters) fn extend_dbus(&mut self, subscription: Option<DBusSubscription>) {
        if let Some(subscription) = subscription {
            self.add_dbus(subscription);
        }
    }

    /// The signals and the `DBus` subscriptions, in the order they were added.
    pub(in crate::adapters) fn into_parts(self) -> (Vec<SignalKind>, Vec<DBusSubscription>) {
        (self.signals, self.dbus)
    }
}

/// `styles`, or the style sheet named after the module when there are none.
pub(in crate::adapters) fn with_default_style(
    mut styles: Vec<StyleSheetName>,
    module_name: &str,
) -> Vec<StyleSheetName> {
    if styles.is_empty()
        && let Ok(default_sheet) = StyleSheetName::new(module_name)
    {
        styles.push(default_sheet);
    }
    styles
}

/// The `signals.surfaces` table, also read as `signals.bars`: `surfaces[name][output].visible`, the same in Lua and Rhai.
///
/// `visible` follows the state the app published, which changes when a transition starts.
#[derive(Debug, serde::Serialize)]
pub(in crate::adapters) struct BarsTable(BTreeMap<String, BTreeMap<String, BarEntry>>);

/// One bar on one output, as a script sees it: a table holding `visible`.
#[derive(Debug)]
struct BarEntry {
    visibility: Visibility,
}

impl serde::Serialize for BarEntry {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut entry = serializer.serialize_struct("BarEntry", 1)?;
        entry.serialize_field("visible", &(self.visibility == Visibility::Shown))?;
        entry.end()
    }
}

impl BarsTable {
    /// The table for `states`.
    pub(in crate::adapters) fn new(states: &BarStatesMap) -> Self {
        let mut bars: BTreeMap<String, BTreeMap<String, BarEntry>> = BTreeMap::new();
        for (site, state) in states {
            let entry = BarEntry {
                visibility: state.visibility(),
            };
            bars.entry(site.bar().as_str().to_string())
                .or_default()
                .insert(site.output().as_str().to_string(), entry);
        }
        Self(bars)
    }
}

/// The `signals.time` table, serialised the same way into Lua and Rhai. `zone_name` is `None`
/// when the zone has no known database name, and reaches Lua as `nil` and Rhai as `()`.
#[derive(Debug, serde::Serialize)]
pub(in crate::adapters) struct TimeTable<'time> {
    rfc3339: String,
    zone_name: Option<&'time str>,
    abbreviation: &'time str,
    offset_seconds: i64,
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    unix: i64,
}

impl<'time> TimeTable<'time> {
    /// The table for `time`.
    pub(in crate::adapters) fn new(time: &'time LocalTime) -> Self {
        Self {
            rfc3339: time.to_string(),
            zone_name: time.zone_name(),
            abbreviation: time.abbreviation(),
            offset_seconds: time.offset_seconds(),
            year: time.year(),
            month: time.month(),
            day: time.day(),
            hour: time.hour(),
            minute: time.minute(),
            second: time.second(),
            unix: time.unix_seconds(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value).to_string())
        }
    }

    #[test]
    fn test_dbus_subscription_needs_the_dbus_type_and_defaults_to_the_session_bus() {
        assert!(dbus_subscription_from(fields(&[("bus", "system")])).is_none());
        assert!(dbus_subscription_from(fields(&[("type", "other")])).is_none());
        let session = dbus_subscription_from(fields(&[("type", "dbus"), ("path", "/a")])).unwrap();
        assert_eq!(
            session,
            DBusSubscription::new(BusType::Session).with_path(Some(Path::new("/a".to_string())))
        );
        let system = dbus_subscription_from(fields(&[("type", "dbus"), ("bus", "system")]));
        assert_eq!(system, Some(DBusSubscription::new(BusType::System)));
    }

    #[test]
    fn test_brightness_is_a_signal_a_script_can_subscribe_to_by_name() {
        assert_eq!(
            signal_kind_named("brightness"),
            Some(SignalKind::Brightness)
        );
    }

    #[test]
    fn test_notifications_is_a_signal_a_script_can_subscribe_to_by_name() {
        assert_eq!(
            signal_kind_named("notifications"),
            Some(SignalKind::Notifications)
        );
    }

    #[test]
    fn test_systray_menu_is_a_signal_of_its_own() {
        assert_eq!(
            signal_kind_named("systray_menu"),
            Some(SignalKind::SystrayMenu)
        );
    }

    #[test]
    fn test_processes_subscribes_to_the_metrics_signal_that_carries_them() {
        assert_eq!(signal_kind_named("processes"), Some(SignalKind::Metrics));
    }

    #[test]
    fn test_battery_is_a_signal_a_script_can_subscribe_to_by_name() {
        assert_eq!(signal_kind_named("battery"), Some(SignalKind::Battery));
    }

    #[test]
    fn test_subscription_set_keeps_named_signals_and_dbus_in_order() {
        let mut set = SubscriptionSet::default();
        set.add_named("time");
        set.add_named("nonsense");
        set.add_dbus(DBusSubscription::new(BusType::Session));
        set.add_named("mpris");
        let (signals, dbus) = set.into_parts();
        assert_eq!(
            signals,
            [SignalKind::Time, SignalKind::DBus, SignalKind::Mpris]
        );
        assert_eq!(dbus.len(), 1);
    }
}
