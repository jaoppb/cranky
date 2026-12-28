//! What was asked of a player and is shown before the player reports it, and which of the
//! player's reports give way to it.
use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

/// How long a requested value is shown over reports that are not near it.
pub(crate) const HOLD: Duration = Duration::from_secs(2);

/// How near a reported position must be to the requested one, in seconds.
const POSITION_TOLERANCE: f64 = 1.5;

/// How near a reported volume must be to the requested one.
const VOLUME_TOLERANCE: f64 = 0.01;

/// What of a player a value is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Quantity {
    /// The position in the track, in seconds.
    Position,
    /// The volume, from 0 to 1.
    Volume,
}

impl Quantity {
    const fn tolerance(self) -> f64 {
        match self {
            Self::Position => POSITION_TOLERANCE,
            Self::Volume => VOLUME_TOLERANCE,
        }
    }
}

/// Whether the value moves on by itself between reports, as the position of a playing track does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Motion {
    Advancing,
    Still,
}

impl Motion {
    fn moved(self, since: Instant, now: Instant) -> f64 {
        match self {
            Self::Advancing => now.saturating_duration_since(since).as_secs_f64(),
            Self::Still => 0.0,
        }
    }
}

/// A value and when it was seen or asked for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sample {
    value: f64,
    seen: Instant,
}

impl Sample {
    pub(crate) const fn new(value: f64, seen: Instant) -> Self {
        Self { value, seen }
    }
}

/// A request not yet confirmed by the player.
#[derive(Debug, Clone, Copy)]
struct Pending {
    target: Sample,
    /// What the player last said, the value shown before the first request when it said nothing
    /// since.
    reported: Sample,
    serial: u64,
}

impl Pending {
    /// Whether `report` is the player having done what was asked: within the tolerance of the
    /// target, and no nearer to where the player would be had it ignored the request.
    fn is_met_by(&self, report: Sample, about: (Quantity, Motion)) -> bool {
        let (quantity, motion) = about;
        let tolerance = quantity.tolerance();
        let latest = self.target.value + motion.moved(self.target.seen, report.seen);
        let ignored = self.reported.value + motion.moved(self.reported.seen, report.seen);
        let within =
            report.value >= self.target.value - tolerance && report.value <= latest + tolerance;
        within && (report.value - latest).abs() <= (report.value - ignored).abs()
    }
}

/// The requests awaiting their player's word, by player and quantity.
#[derive(Debug, Default)]
pub(crate) struct Requested {
    pending: HashMap<(String, Quantity), Pending>,
    serial: u64,
}

impl Requested {
    /// Records that `target` was asked of `key`, which shows `shown` now; the number that names
    /// this request.
    pub(crate) fn request(&mut self, key: (String, Quantity), change: (Sample, f64)) -> u64 {
        let (shown, target) = change;
        self.serial = self.serial.wrapping_add(1);
        let reported = self.pending.get(&key).map_or(shown, |last| last.reported);
        let pending = Pending {
            target: Sample::new(target, shown.seen),
            reported,
            serial: self.serial,
        };
        self.pending.insert(key, pending);
        self.serial
    }

    /// The value to show now that the player of `key` reports `report`: the requested one until
    /// the report meets it.
    pub(crate) fn report(&mut self, key: &(String, Quantity), heard: (Sample, Motion)) -> f64 {
        let (report, motion) = heard;
        let Some(pending) = self.pending.get_mut(key) else {
            return report.value;
        };
        if pending.is_met_by(report, (key.1, motion)) {
            self.pending.remove(key);
            return report.value;
        }
        pending.reported = report;
        pending.target.value
    }

    /// Gives up on the request `serial` of `key`, unless a later one replaced it: what the player
    /// last said.
    pub(crate) fn give_up(&mut self, key: &(String, Quantity), serial: u64) -> Option<f64> {
        if self.pending.get(key)?.serial != serial {
            return None;
        }
        self.drop_request(key)
    }

    /// Forgets the request of `key`, whatever it is: what the player last said.
    pub(crate) fn drop_request(&mut self, key: &(String, Quantity)) -> Option<f64> {
        self.pending
            .remove(key)
            .map(|pending| pending.reported.value)
    }
}
