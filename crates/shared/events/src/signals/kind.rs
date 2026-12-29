//! The kinds of signal a module can subscribe to, and the streams that turn those kinds into
//! something a module actor can await.

use std::collections::HashSet;

use futures_util::StreamExt;
use futures_util::stream::{BoxStream, SelectAll};
use tokio::sync::watch;
use tokio_stream::wrappers::WatchStream;

use super::hub::SignalHub;

/// A state source a module can subscribe to in its `metadata()`; the module re-renders only when
/// one of its sources changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SignalKind {
    /// The local clock.
    Time,
    /// Hyprland workspaces, monitors and focus.
    Hyprland,
    /// Properties and signals from the `DBus` subscriptions scripts declare.
    DBus,
    /// Status notifier (tray) items.
    Systray,
    /// The open menu of a tray item.
    SystrayMenu,
    /// System metrics such as CPU, memory and disks.
    Metrics,
    /// Media players over MPRIS.
    Mpris,
    /// The batteries of the machine, over `UPower`.
    Battery,
    /// The brightness of the monitors that have a backlight.
    Brightness,
    /// The default audio output and input devices.
    Audio,
    /// The notifications of the session.
    Notifications,
    /// Whether each bar is shown or hidden, per output; wakes on every change, whoever made it.
    Bars,
}

/// A stream that yields `kind` for the current value of `receiver` and for each change after it.
fn changes_of<T>(receiver: watch::Receiver<T>, kind: SignalKind) -> BoxStream<'static, SignalKind>
where
    T: Clone + Send + Sync + 'static,
{
    WatchStream::new(receiver).map(move |_| kind).boxed()
}

impl SignalHub {
    pub(crate) fn signal_to_stream(&self, kind: SignalKind) -> BoxStream<'static, SignalKind> {
        match kind {
            SignalKind::Time => changes_of(self.time_rx(), kind),
            SignalKind::Hyprland => changes_of(self.hyprland_rx(), kind),
            SignalKind::Systray => changes_of(self.systray_rx(), kind),
            SignalKind::SystrayMenu => changes_of(self.systray_menu_rx(), kind),
            SignalKind::Metrics => changes_of(self.metrics_rx(), kind),
            SignalKind::Mpris => changes_of(self.mpris_rx(), kind),
            SignalKind::Battery => changes_of(self.battery_rx(), kind),
            SignalKind::Brightness => changes_of(self.brightness_rx(), kind),
            SignalKind::Audio => changes_of(self.audio_rx(), kind),
            SignalKind::Notifications => changes_of(self.notifications_rx(), kind),
            SignalKind::DBus => changes_of(self.dbus_rx(), kind),
            SignalKind::Bars => changes_of(self.bars_rx(), kind),
        }
    }

    /// One stream that yields the kind of each signal in `subs` whenever its state changes.
    pub fn subscribe_streams(
        &self,
        subs: &[SignalKind],
    ) -> SelectAll<BoxStream<'static, SignalKind>> {
        let mut seen = HashSet::new();
        subs.iter()
            .filter(|kind| seen.insert(**kind))
            .map(|kind| self.signal_to_stream(*kind))
            .collect()
    }
}
