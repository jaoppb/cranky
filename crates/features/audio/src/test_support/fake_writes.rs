//! How the fake server applies the changes it is asked to make.
use pulseaudio::protocol::{Command, PulseError, SinkInfo, SourceInfo};

/// Applies `command` to the fake's devices; `false` when it changes no device.
pub(super) const fn apply(command: &Command, sink: &mut SinkInfo, source: &mut SourceInfo) -> bool {
    match command {
        Command::SetSinkVolume(params) => sink.cvolume = params.volume,
        Command::SetSinkMute(params) => sink.muted = params.mute,
        Command::SetSourceVolume(params) => source.cvolume = params.volume,
        Command::SetSourceMute(params) => source.muted = params.mute,
        _ => return false,
    }
    true
}

/// The errors of a server that refuses to change anything.
pub(super) const REFUSAL: PulseError = PulseError::NoEntity;
