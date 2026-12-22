//! The default audio devices of the machine, as the audio service publishes them.
use serde::{Deserialize, Serialize};

/// Whether the audio server has been read and can be trusted; `bool` in scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(into = "bool", from = "bool")]
pub enum Availability {
    /// A server is connected and was read.
    Available,
    /// No server is connected, or none has been read yet.
    #[default]
    Unavailable,
}
impl From<bool> for Availability {
    fn from(available: bool) -> Self {
        if available {
            Self::Available
        } else {
            Self::Unavailable
        }
    }
}
impl From<Availability> for bool {
    fn from(availability: Availability) -> Self {
        availability == Availability::Available
    }
}

/// Whether a device is muted; `bool` in scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(into = "bool", from = "bool")]
pub enum Mute {
    /// The device is muted.
    Muted,
    /// The device is audible.
    #[default]
    Unmuted,
}
impl From<bool> for Mute {
    fn from(muted: bool) -> Self {
        if muted { Self::Muted } else { Self::Unmuted }
    }
}
impl From<Mute> for bool {
    fn from(mute: Mute) -> Self {
        mute == Mute::Muted
    }
}

/// One default device: the server's name for it, a label, its volume and whether it is muted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AudioDevice {
    name: String,
    description: String,
    volume: u32,
    muted: Mute,
}

impl AudioDevice {
    /// A device at `volume` percent of its norm.
    #[must_use]
    pub fn new((name, description): (String, String), volume: u32, muted: Mute) -> Self {
        Self {
            name,
            description,
            volume,
            muted,
        }
    }

    /// The server's name for the device.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The label a person reads.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The volume as a percentage of the device's norm; it may be over 100.
    #[must_use]
    pub const fn volume(&self) -> u32 {
        self.volume
    }

    /// Whether the device is muted.
    #[must_use]
    pub const fn muted(&self) -> Mute {
        self.muted
    }
}

/// Which default device a script's `sys.audio` call is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioTarget {
    /// The default output device.
    Sink,
    /// The default input device.
    Source,
}

/// What a script asks to do to a default device, with the numbers as it wrote them, rounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioChange {
    /// Set the volume to this percentage.
    SetVolume(i64),
    /// Move the volume by this many percentage points.
    StepVolume(i64),
    /// Mute or unmute.
    SetMute(Mute),
    /// Mute an audible device and unmute a muted one.
    ToggleMute,
}

/// One `sys.audio` call on its way to the audio service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioRequest {
    target: AudioTarget,
    change: AudioChange,
}

impl AudioRequest {
    /// A request to make `change` to the default device `target` names.
    #[must_use]
    pub const fn new(target: AudioTarget, change: AudioChange) -> Self {
        Self { target, change }
    }

    /// The device the request is about.
    #[must_use]
    pub const fn target(self) -> AudioTarget {
        self.target
    }

    /// What is asked of it.
    #[must_use]
    pub const fn change(self) -> AudioChange {
        self.change
    }
}

/// What `signals.audio` holds: the default output and input devices, `None` when there is none.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct AudioState {
    available: Availability,
    sink: Option<AudioDevice>,
    source: Option<AudioDevice>,
}

impl AudioState {
    /// The state of a server that was read, with its default `sink` and `source`.
    #[must_use]
    pub const fn connected(sink: Option<AudioDevice>, source: Option<AudioDevice>) -> Self {
        Self {
            available: Availability::Available,
            sink,
            source,
        }
    }

    /// Whether a server is connected and was read.
    #[must_use]
    pub const fn available(&self) -> Availability {
        self.available
    }

    /// The default output device.
    #[must_use]
    pub const fn sink(&self) -> Option<&AudioDevice> {
        self.sink.as_ref()
    }

    /// The default input device.
    #[must_use]
    pub const fn source(&self) -> Option<&AudioDevice> {
        self.source.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_the_default_state_is_unavailable_with_no_devices() {
        let value = serde_json::to_value(AudioState::default()).unwrap();
        assert_eq!(
            value,
            json!({"available": false, "sink": null, "source": null})
        );
    }

    #[test]
    fn test_a_device_serialises_with_exactly_its_four_keys() {
        let device = AudioDevice::new(("alsa".into(), "Speakers".into()), 40, Mute::Muted);
        let value = serde_json::to_value(AudioState::connected(Some(device), None)).unwrap();
        assert_eq!(
            value,
            json!({
                "available": true,
                "sink": {"name": "alsa", "description": "Speakers", "volume": 40, "muted": true},
                "source": null
            })
        );
    }
}
