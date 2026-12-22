//! The frames the fake server writes, built with the protocol crate's own encoders.
use std::ffi::CString;

use pulseaudio::protocol::{
    self, ChannelMap, ChannelVolume, Command, CommandReply, MAX_VERSION, Prop, Props, ServerInfo,
    SinkInfo, SourceInfo, SubscriptionEvent, SubscriptionEventFacility, SubscriptionEventType,
    Volume,
};

/// The value of the property every fake device carries.
#[cfg(test)]
pub(crate) const PROPERTY_VALUE: &[u8] = b"fake-value\0";

fn name(text: &str) -> CString {
    CString::new(text).unwrap_or_default()
}

fn stereo(raw: u32) -> ChannelVolume {
    let mut volume = ChannelVolume::empty();
    volume.push(Volume::from_u32_clamped(raw));
    volume.push(Volume::from_u32_clamped(raw));
    volume
}

fn props() -> Props {
    let mut props = Props::new();
    props.set(Prop::ApplicationName, c"fake-value");
    props
}

/// The sink the fake starts with: stereo at half volume, muted.
pub(crate) fn sink() -> SinkInfo {
    let mut sink = SinkInfo::new_dummy(7);
    sink.name = name("fake-sink");
    sink.description = Some(name("Fake Speakers"));
    sink.cvolume = stereo(0x8000);
    sink.muted = true;
    sink.props = props();
    sink
}

/// The source the fake starts with: a microphone at full volume.
pub(crate) fn source() -> SourceInfo {
    SourceInfo {
        index: 9,
        name: name("fake-source"),
        description: Some(name("Fake Microphone")),
        channel_map: ChannelMap::stereo(),
        cvolume: stereo(0x10000),
        props: props(),
        ..SourceInfo::default()
    }
}

/// The server's description, naming the fake's sink and source as the defaults.
pub(crate) fn server_info() -> ServerInfo {
    ServerInfo {
        default_sink_name: Some(sink().name),
        default_source_name: Some(source().name),
        ..ServerInfo::default()
    }
}

/// The frame of the reply `value` to request `seq`; empty when it cannot be encoded.
pub(crate) fn reply<T: CommandReply + protocol::TagStructWrite>(seq: u32, value: &T) -> Vec<u8> {
    let mut frame = Vec::new();
    if protocol::write_reply_message(&mut frame, seq, value, MAX_VERSION).is_err() {
        frame.clear();
    }
    frame
}

/// The frame of the event that says a sink changed.
pub(crate) fn event() -> Vec<u8> {
    let event = Command::SubscribeEvent(SubscriptionEvent {
        event_facility: SubscriptionEventFacility::Sink,
        event_type: SubscriptionEventType::Changed,
        index: Some(7),
    });
    let mut frame = Vec::new();
    if protocol::write_command_message(&mut frame, u32::MAX, &event, MAX_VERSION).is_err() {
        frame.clear();
    }
    frame
}
