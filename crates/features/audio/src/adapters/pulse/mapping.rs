//! What the server's replies mean as devices.
use std::ffi::{CStr, CString};

use cranky_events::state::audio::{AudioDevice, Mute};
use pulseaudio::protocol::{ChannelVolume, SinkInfo, SourceInfo, Volume};

use crate::domain::{text, volume};

/// The device of a sink.
pub(super) fn sink(info: &SinkInfo) -> AudioDevice {
    device(
        (&info.name, info.description.as_ref()),
        &info.cvolume,
        info.muted,
    )
}

/// The device of a source; `None` for the monitor of a sink, which is no microphone.
pub(super) fn source(info: &SourceInfo) -> Option<AudioDevice> {
    if info.monitor_of_sink_index.is_some() {
        return None;
    }
    Some(device(
        (&info.name, info.description.as_ref()),
        &info.cvolume,
        info.muted,
    ))
}

fn device(
    (name, description): (&CStr, Option<&CString>),
    channels: &ChannelVolume,
    muted: impl Into<Mute>,
) -> AudioDevice {
    let name = text::bounded(name.to_bytes());
    let description = description.map(|label| label.to_bytes());
    let description = text::description(description, &name);
    let raw: Vec<u32> = channels.channels().iter().map(Volume::as_u32).collect();
    AudioDevice::new((name, description), volume::percent(&raw), muted.into())
}
