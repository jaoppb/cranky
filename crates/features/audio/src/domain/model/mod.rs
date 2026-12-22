//! What the service believes about each default device: the values scripts have asked for and
//! the ones the server was last told or read to hold.
use std::collections::VecDeque;

use cranky_events::state::audio::{AudioChange, AudioDevice, AudioRequest, AudioTarget, Mute};

/// The highest volume `set_volume` asks for, and the floor of the ceiling of a step.
const FULL: u32 = 100;

/// The value one write gives a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// Every channel at this percentage.
    Volume(u32),
    /// Muted or not.
    Mute(Mute),
}

/// One change to send to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Write {
    target: AudioTarget,
    setting: Setting,
}

impl Write {
    /// A change of the default device `target` names.
    #[must_use]
    pub const fn new(target: AudioTarget, setting: Setting) -> Self {
        Self { target, setting }
    }

    /// The device to change.
    #[must_use]
    pub const fn target(self) -> AudioTarget {
        self.target
    }

    /// The value to give it.
    #[must_use]
    pub const fn setting(self) -> Setting {
        self.setting
    }
}

/// A write that was handed out, with what the server held before it.
#[derive(Debug, Clone, Copy)]
pub struct Sent {
    write: Write,
    prior: Setting,
}

impl Sent {
    /// What to send.
    #[must_use]
    pub const fn write(self) -> Write {
        self.write
    }
}

/// Whether a request found a device to apply to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acceptance {
    /// The model holds the asked value.
    Accepted,
    /// There is no such device, or no read yet, so the request is dropped.
    NoDevice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Volume,
    Mute,
}

/// The wanted value and the server's; they differ exactly while a write is still to be sent.
#[derive(Debug, Clone, Copy)]
struct Slot<T> {
    wanted: T,
    server: T,
}

impl<T: Copy + PartialEq> Slot<T> {
    const fn settled(value: T) -> Self {
        Self {
            wanted: value,
            server: value,
        }
    }

    fn is_unsent(self) -> bool {
        self.wanted != self.server
    }

    /// Takes what was read, unless a change is still to be sent.
    fn read(&mut self, value: T) {
        if !self.is_unsent() {
            *self = Self::settled(value);
        }
    }

    /// Marks the wanted value as sent, returning it and the one the server held.
    const fn send(&mut self) -> (T, T) {
        let prior = self.server;
        self.server = self.wanted;
        (self.wanted, prior)
    }

    const fn discard(&mut self) {
        self.wanted = self.server;
    }
}

#[derive(Debug)]
struct DeviceModel {
    name: String,
    volume: Slot<u32>,
    muted: Slot<Mute>,
}

impl DeviceModel {
    fn new(device: &AudioDevice) -> Self {
        Self {
            name: device.name().to_owned(),
            volume: Slot::settled(device.volume()),
            muted: Slot::settled(device.muted()),
        }
    }

    fn apply(&mut self, change: AudioChange) -> Field {
        match change {
            AudioChange::SetVolume(percent) => self.volume.wanted = clamped(percent, FULL),
            AudioChange::StepVolume(delta) => {
                self.volume.wanted = stepped(self.volume.wanted, delta);
            }
            AudioChange::SetMute(mute) => return self.mute(mute),
            AudioChange::ToggleMute => return self.mute(toggled(self.muted.wanted)),
        }
        Field::Volume
    }

    const fn mute(&mut self, mute: Mute) -> Field {
        self.muted.wanted = mute;
        Field::Mute
    }

    fn is_unsent(&self, field: Field) -> bool {
        match field {
            Field::Volume => self.volume.is_unsent(),
            Field::Mute => self.muted.is_unsent(),
        }
    }

    /// The setting to send for `field` and the one it replaces.
    const fn send(&mut self, field: Field) -> (Setting, Setting) {
        match field {
            Field::Volume => {
                let (value, prior) = self.volume.send();
                (Setting::Volume(value), Setting::Volume(prior))
            }
            Field::Mute => {
                let (value, prior) = self.muted.send();
                (Setting::Mute(value), Setting::Mute(prior))
            }
        }
    }

    /// Forgets what was not sent, and that `refused` was.
    const fn restore(&mut self, refused: Setting) {
        match refused {
            Setting::Volume(prior) => self.volume.server = prior,
            Setting::Mute(prior) => self.muted.server = prior,
        }
        self.volume.discard();
        self.muted.discard();
    }
}

/// `percent` held between 0 and `ceiling`.
fn clamped(percent: i64, ceiling: u32) -> u32 {
    u32::try_from(percent.clamp(0, i64::from(ceiling))).unwrap_or(ceiling)
}

/// `volume` moved by `delta`, never above the higher of 100 and `volume`, so a step up from
/// over 100 stays put and a step never moves against its sign.
fn stepped(volume: u32, delta: i64) -> u32 {
    clamped(i64::from(volume).saturating_add(delta), volume.max(FULL))
}

const fn toggled(mute: Mute) -> Mute {
    match mute {
        Mute::Muted => Mute::Unmuted,
        Mute::Unmuted => Mute::Muted,
    }
}

/// The models of the two default devices, and the order their unsent changes are sent in.
#[derive(Debug, Default)]
pub struct Model {
    sink: Option<DeviceModel>,
    source: Option<DeviceModel>,
    queue: VecDeque<(AudioTarget, Field)>,
}

impl Model {
    const fn device(&mut self, target: AudioTarget) -> &mut Option<DeviceModel> {
        match target {
            AudioTarget::Sink => &mut self.sink,
            AudioTarget::Source => &mut self.source,
        }
    }

    /// Applies `request` to its device's model at once.
    pub fn accept(&mut self, request: AudioRequest) -> Acceptance {
        let target = request.target();
        let Some(device) = self.device(target) else {
            return Acceptance::NoDevice;
        };
        let field = device.apply(request.change());
        if !self.queue.contains(&(target, field)) {
            self.queue.push_back((target, field));
        }
        Acceptance::Accepted
    }

    /// Takes in a read of both default devices: a changed device replaces its model, and the
    /// same one updates the fields with nothing left to send.
    pub fn read(&mut self, sink: Option<&AudioDevice>, source: Option<&AudioDevice>) {
        refresh(&mut self.sink, sink);
        refresh(&mut self.source, source);
    }

    /// The next change to send, which the model then counts as the server's.
    pub fn next_write(&mut self) -> Option<Sent> {
        let mut next = None;
        while next.is_none() {
            let (target, field) = self.queue.pop_front()?;
            next = self.send(target, field);
        }
        next
    }

    /// The write of `field` of `target`, when it still differs from the server's.
    fn send(&mut self, target: AudioTarget, field: Field) -> Option<Sent> {
        let device = self.device(target).as_mut()?;
        if !device.is_unsent(field) {
            return None;
        }
        let (setting, prior) = device.send(field);
        let write = Write::new(target, setting);
        Some(Sent { write, prior })
    }

    /// Puts back what the server refused to change, and drops the device's unsent changes.
    pub const fn refused(&mut self, sent: Sent) {
        if let Some(device) = self.device(sent.write.target()) {
            device.restore(sent.prior);
        }
    }
}

fn refresh(model: &mut Option<DeviceModel>, read: Option<&AudioDevice>) {
    let Some(read) = read else {
        *model = None;
        return;
    };
    match model {
        Some(device) if device.name == read.name() => {
            device.volume.read(read.volume());
            device.muted.read(read.muted());
        }
        _ => *model = Some(DeviceModel::new(read)),
    }
}

#[cfg(test)]
mod tests;
