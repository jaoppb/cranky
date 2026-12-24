//! Batteries, backlights and audio devices.

use cranky_events::signals::{SignalHub, SignalKind};
use cranky_events::state::audio::{AudioDevice, AudioState, Mute};
use cranky_events::state::battery::{BatteryDevice, BatteryReading, BatteryState, ChargeState};
use cranky_events::state::brightness::{BrightnessState, MonitorBrightness};

const fn discharging(percentage: f64) -> BatteryReading {
    BatteryReading::new(percentage, ChargeState::Discharging)
        .with_times(Some(12_900), None)
        .with_power(9.4, Some(91.0))
}

fn publish_batteries(
    hub: &SignalHub,
    total: &BatteryReading,
    devices: &[(&str, BatteryReading)],
) -> Vec<SignalKind> {
    let devices = devices
        .iter()
        .map(|(name, reading)| BatteryDevice::new(*name, reading.clone()))
        .collect();
    hub.battery_tx()
        .send_replace(BatteryState::new(total.clone(), devices));
    vec![SignalKind::Battery]
}

fn one_battery(hub: &SignalHub, reading: BatteryReading) -> Vec<SignalKind> {
    publish_batteries(hub, &reading.clone(), &[("BAT0", reading)])
}

/// One battery at 73 %.
pub(crate) fn battery(hub: &SignalHub) -> Vec<SignalKind> {
    one_battery(hub, discharging(73.0))
}

pub(crate) fn battery_low(hub: &SignalHub) -> Vec<SignalKind> {
    one_battery(hub, discharging(15.0))
}

pub(crate) fn battery_critical(hub: &SignalHub) -> Vec<SignalKind> {
    one_battery(hub, discharging(5.0))
}

pub(crate) fn battery_charging(hub: &SignalHub) -> Vec<SignalKind> {
    let reading = BatteryReading::new(60.0, ChargeState::Charging)
        .with_times(None, Some(2_700))
        .with_power(28.0, Some(91.0));
    one_battery(hub, reading)
}

/// No time remaining and no health.
pub(crate) fn battery_unknown(hub: &SignalHub) -> Vec<SignalKind> {
    one_battery(hub, BatteryReading::new(50.0, ChargeState::Unknown))
}

fn two_batteries(hub: &SignalHub, names: (&str, &str)) -> Vec<SignalKind> {
    let devices = [(names.0, discharging(73.0)), (names.1, discharging(41.0))];
    publish_batteries(hub, &discharging(57.0), &devices)
}

pub(crate) fn batteries(hub: &SignalHub) -> Vec<SignalKind> {
    two_batteries(hub, ("BAT0", "BAT1"))
}

pub(crate) fn batteries_with_long_names(hub: &SignalHub) -> Vec<SignalKind> {
    let names = (
        "primary internal lithium polymer battery pack in the base of the laptop",
        "secondary removable extended capacity battery in the media bay slot",
    );
    two_batteries(hub, names)
}

fn backlights(hub: &SignalHub, monitors: &[(&str, u8)]) -> Vec<SignalKind> {
    let monitors = monitors
        .iter()
        .map(|(name, percent)| {
            let brightness = MonitorBrightness::new(*percent, "backlight");
            ((*name).to_owned(), brightness)
        })
        .collect();
    hub.brightness_tx()
        .send_replace(BrightnessState::new(monitors));
    vec![SignalKind::Brightness]
}

/// DP-1 at 60 %.
pub(crate) fn backlight(hub: &SignalHub) -> Vec<SignalKind> {
    backlights(hub, &[("DP-1", 60)])
}

pub(crate) fn two_backlights(hub: &SignalHub) -> Vec<SignalKind> {
    backlights(hub, &[("DP-1", 60), ("HDMI-A-1", 35)])
}

pub(crate) fn long_backlight_name(hub: &SignalHub) -> Vec<SignalKind> {
    let long = "external-ultrawide-reference-monitor-on-the-left-hand-side-of-the-desk";
    backlights(hub, &[("DP-1", 60), (long, 35)])
}

/// The output at `volume`, with an input at 80 % beside it.
fn audio(hub: &SignalHub, (volume, muted): (u32, Mute)) -> Vec<SignalKind> {
    let device = |description: &str, level, mute| {
        AudioDevice::new(("alsa".to_owned(), description.to_owned()), level, mute)
    };
    let sink = device("Speakers", volume, muted);
    let source = device("Microphone", 80, Mute::Unmuted);
    hub.audio_tx()
        .send_replace(AudioState::connected(Some(sink), Some(source)));
    vec![SignalKind::Audio]
}

pub(crate) fn volume(hub: &SignalHub) -> Vec<SignalKind> {
    audio(hub, (45, Mute::Unmuted))
}

pub(crate) fn muted(hub: &SignalHub) -> Vec<SignalKind> {
    audio(hub, (45, Mute::Muted))
}

pub(crate) fn loud(hub: &SignalHub) -> Vec<SignalKind> {
    audio(hub, (140, Mute::Unmuted))
}
