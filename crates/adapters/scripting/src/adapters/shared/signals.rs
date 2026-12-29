//! Which hub state each signal publishes under which key of a script's `signals`, in which order.
//!
//! An engine only says how a value becomes its own value; the choice of key, value and order is
//! made here once, so one engine cannot publish a signal the other does not.
use super::subscriptions::{BarsTable, TimeTable};
use cranky_events::signals::{SignalHub, SignalKind};
use tokio::sync::watch;

/// The signals a refresh can publish, in the order it publishes them; each one changed is
/// published once, however often `changed` repeats it.
const PUBLISHED_SIGNALS: [SignalKind; 12] = [
    SignalKind::Time,
    SignalKind::Hyprland,
    SignalKind::Systray,
    SignalKind::SystrayMenu,
    SignalKind::Metrics,
    SignalKind::Mpris,
    SignalKind::Battery,
    SignalKind::Brightness,
    SignalKind::Audio,
    SignalKind::Notifications,
    SignalKind::DBus,
    SignalKind::Bars,
];

/// Where an engine puts the value of a signal: its `signals` table or map.
pub(in crate::adapters) trait SignalSink {
    /// What stops a publication.
    type Error;

    /// Sets `key` to `value` in the engine's own representation. A value that does not convert
    /// is the sink's to skip and log.
    ///
    /// # Errors
    ///
    /// Returns the engine's error when `key` cannot be set.
    fn set(&mut self, key: &str, value: &impl serde::Serialize) -> Result<(), Self::Error>;
}

/// Publishes every signal of `changed` from `hub` into `sink`, each once and in a fixed order.
///
/// # Errors
///
/// Returns the first error `sink` reports; the signals after it are not published.
pub(in crate::adapters) fn publish_changed<S: SignalSink>(
    sink: &mut S,
    hub: &SignalHub,
    changed: &[SignalKind],
) -> Result<(), S::Error> {
    PUBLISHED_SIGNALS
        .into_iter()
        .filter(|signal| changed.contains(signal))
        .try_for_each(|signal| publish(sink, hub, signal))
}

/// The current value of `receiver`, cloned so the channel is not held while it converts.
fn snapshot<T: Clone>(receiver: &watch::Receiver<T>) -> T {
    receiver.borrow().clone()
}

/// Publishes the `signal` state of `hub` under its key.
fn publish<S: SignalSink>(
    sink: &mut S,
    hub: &SignalHub,
    signal: SignalKind,
) -> Result<(), S::Error> {
    match signal {
        SignalKind::Time => sink.set("time", &TimeTable::new(&snapshot(&hub.time_rx()))),
        SignalKind::Hyprland => sink.set("hyprland", &snapshot(&hub.hyprland_rx())),
        SignalKind::DBus => sink.set("dbus", snapshot(&hub.dbus_rx()).properties()),
        SignalKind::Systray => {
            let systray = snapshot(&hub.systray_rx());
            sink.set("systray", &systray.items().values().collect::<Vec<_>>())
        }
        SignalKind::SystrayMenu => sink.set("systray_menu", &snapshot(&hub.systray_menu_rx())),
        SignalKind::Metrics => sink.set("metrics", &snapshot(&hub.metrics_rx())),
        SignalKind::Mpris => sink.set("mpris", &snapshot(&hub.mpris_rx())),
        SignalKind::Battery => sink.set("battery", &snapshot(&hub.battery_rx())),
        SignalKind::Brightness => sink.set("brightness", &snapshot(&hub.brightness_rx())),
        SignalKind::Audio => sink.set("audio", &snapshot(&hub.audio_rx())),
        SignalKind::Notifications => sink.set("notifications", &snapshot(&hub.notifications_rx())),
        SignalKind::Bars => publish_surfaces(sink, &BarsTable::new(&snapshot(&hub.bars_rx()))),
    }
}

/// Publishes `table` as `signals.surfaces`, and as `signals.bars`, its deprecated spelling.
fn publish_surfaces<S: SignalSink>(sink: &mut S, table: &BarsTable) -> Result<(), S::Error> {
    sink.set("surfaces", table)?;
    sink.set("bars", table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;

    #[derive(Default)]
    struct Keys(Vec<String>);

    impl SignalSink for Keys {
        type Error = Infallible;

        fn set(&mut self, key: &str, _value: &impl serde::Serialize) -> Result<(), Infallible> {
            self.0.push(key.to_string());
            Ok(())
        }
    }

    struct Fails(usize);

    impl SignalSink for Fails {
        type Error = String;

        fn set(&mut self, key: &str, _value: &impl serde::Serialize) -> Result<(), String> {
            self.0 = self.0.saturating_add(1);
            Err(key.to_string())
        }
    }

    /// Every kind, in no particular order.
    const ALL_KINDS: [SignalKind; 12] = [
        SignalKind::Bars,
        SignalKind::Notifications,
        SignalKind::DBus,
        SignalKind::Mpris,
        SignalKind::Battery,
        SignalKind::Brightness,
        SignalKind::Audio,
        SignalKind::Metrics,
        SignalKind::Systray,
        SignalKind::SystrayMenu,
        SignalKind::Hyprland,
        SignalKind::Time,
    ];

    #[test]
    fn test_published_signals_cover_every_kind() {
        let hub = SignalHub::new(cranky_config::domain::Config::default());
        let mut keys = Keys::default();
        let all = ALL_KINDS;
        publish_changed(&mut keys, &hub, &all).unwrap();
        assert_eq!(
            keys.0,
            [
                "time",
                "hyprland",
                "systray",
                "systray_menu",
                "metrics",
                "mpris",
                "battery",
                "brightness",
                "audio",
                "notifications",
                "dbus",
                "surfaces",
                "bars"
            ]
        );
    }

    #[test]
    fn test_each_changed_signal_is_published_once_and_others_not() {
        let hub = SignalHub::new(cranky_config::domain::Config::default());
        let mut keys = Keys::default();
        let changed = [SignalKind::DBus, SignalKind::DBus, SignalKind::Time];
        publish_changed(&mut keys, &hub, &changed).unwrap();
        assert_eq!(keys.0, ["time", "dbus"]);
    }

    #[test]
    fn test_a_failing_sink_stops_the_publication() {
        let mut sink = Fails(0);
        let hub = SignalHub::new(cranky_config::domain::Config::default());
        let changed = [SignalKind::Time, SignalKind::Mpris];
        assert_eq!(
            publish_changed(&mut sink, &hub, &changed),
            Err("time".into())
        );
        assert_eq!(sink.0, 1);
    }
}
