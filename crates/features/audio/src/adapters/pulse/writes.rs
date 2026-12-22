//! The commands that change a device: what the last read said to address them to, and with how
//! many channels.
use std::ffi::{CStr, CString};

use cranky_events::state::audio::{AudioTarget, Mute};
use pulseaudio::protocol::{
    ChannelVolume, Command, SetDeviceMuteParams, SetDeviceVolumeParams, Volume,
};

use crate::domain::model::{Setting, Write};
use crate::domain::volume;

/// A device as the server names it, which the bounded name published to scripts may not be.
#[derive(Debug)]
struct Device {
    name: CString,
    channels: usize,
}

/// The default devices of the last read.
#[derive(Debug, Default)]
pub(super) struct Targets {
    sink: Option<Device>,
    source: Option<Device>,
}

impl Targets {
    const fn slot(&mut self, target: AudioTarget) -> &mut Option<Device> {
        match target {
            AudioTarget::Sink => &mut self.sink,
            AudioTarget::Source => &mut self.source,
        }
    }

    pub(super) fn forget(&mut self, target: AudioTarget) {
        *self.slot(target) = None;
    }

    pub(super) fn remember(
        &mut self,
        target: AudioTarget,
        (name, volume): (&CStr, &ChannelVolume),
    ) {
        *self.slot(target) = Some(Device {
            name: name.to_owned(),
            channels: volume.channels().len(),
        });
    }

    /// The command that makes `write`; `None` when its device was not read.
    pub(super) fn command(&mut self, write: Write) -> Option<Command> {
        let target = write.target();
        let device = self.slot(target).as_ref()?;
        Some(match write.setting() {
            Setting::Volume(percent) => volume_command(target, device, percent),
            Setting::Mute(mute) => mute_command(target, device, mute),
        })
    }
}

fn volume_command(target: AudioTarget, device: &Device, percent: u32) -> Command {
    let raw = Volume::from_u32_clamped(volume::raw(percent));
    let mut channels = ChannelVolume::empty();
    for _ in 0..device.channels {
        channels.push(raw);
    }
    let params = SetDeviceVolumeParams {
        device_index: None,
        device_name: Some(device.name.clone()),
        volume: channels,
    };
    match target {
        AudioTarget::Sink => Command::SetSinkVolume(params),
        AudioTarget::Source => Command::SetSourceVolume(params),
    }
}

fn mute_command(target: AudioTarget, device: &Device, mute: Mute) -> Command {
    let params = SetDeviceMuteParams {
        device_index: None,
        device_name: Some(device.name.clone()),
        mute: mute.into(),
    };
    match target {
        AudioTarget::Sink => Command::SetSinkMute(params),
        AudioTarget::Source => Command::SetSourceMute(params),
    }
}
