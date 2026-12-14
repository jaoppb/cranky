//! What is known of each external display, so the bus is only read when something needs it.
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use super::DEVICE_PREFIX;
use crate::domain::Backlight;
use crate::ports::DdcError;

/// What reading a display gave: the level and highest level, or why it has no brightness.
pub(super) type Reading = Result<(u16, u16), DdcError>;

/// Whether a display answered, and what it said.
#[derive(Debug)]
enum Display {
    /// The display answered with its level, at `read_at` (never, once a write failed).
    Ready {
        bus: u32,
        level: u16,
        max: u16,
        read_at: Option<Instant>,
    },
    /// The display on `bus` gave no brightness; it is not asked again while its output stays.
    Unavailable { bus: u32 },
}

impl Display {
    const fn bus(&self) -> u32 {
        match self {
            Self::Ready { bus, .. } | Self::Unavailable { bus } => *bus,
        }
    }

    /// The level and read time of a display that answered on `bus`.
    const fn ready_on(&mut self, bus: u32) -> Option<(&mut u16, &mut Option<Instant>)> {
        match self {
            Self::Ready {
                bus: own,
                level,
                read_at,
                ..
            } if *own == bus => Some((level, read_at)),
            _ => None,
        }
    }

    /// What reading the display on `bus` at `now` makes of `previous`: what it answered with a
    /// highest level, else what it answered before, else a display with no brightness.
    fn after(reading: Reading, previous: Option<&Self>, (bus, now): (u32, Instant)) -> Self {
        let read_at = Some(now);
        match (reading, previous) {
            (Ok((level, max)), _) if max > 0 => Self::Ready {
                bus,
                level,
                max,
                read_at,
            },
            (_, Some(&Self::Ready { level, max, .. })) => Self::Ready {
                bus,
                level,
                max,
                read_at,
            },
            _ => Self::Unavailable { bus },
        }
    }
}

/// Whether a write request found a worker already writing to the bus.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Worker {
    /// Nothing was writing: the caller starts a worker for the bus.
    Start,
    /// A worker is writing and will pick the new value up.
    Running,
}

/// The displays by output, the value waiting to be written to each bus, and the buses a worker
/// is writing to.
#[derive(Debug, Default)]
pub(super) struct DisplayCache {
    displays: BTreeMap<String, Display>,
    pending: BTreeMap<u32, u16>,
    writing: BTreeSet<u32>,
}

impl DisplayCache {
    /// Forgets the outputs that are gone or moved to another bus, and says which of `present`
    /// are to be read now: the new ones, and the ones last read `refresh` ago or more.
    pub(super) fn plan(
        &mut self,
        present: &[(String, u32)],
        (now, refresh): (Instant, Duration),
    ) -> Vec<(String, u32)> {
        self.displays
            .retain(|output, display| present.contains(&(output.clone(), display.bus())));
        present
            .iter()
            .filter(|(output, bus)| self.is_due((output, *bus), (now, refresh)))
            .cloned()
            .collect()
    }

    /// Whether the display of `output` on `bus` is to be read.
    fn is_due(&self, (output, bus): (&str, u32), (now, refresh): (Instant, Duration)) -> bool {
        let busy = self.writing.contains(&bus) || self.pending.contains_key(&bus);
        match self.displays.get(output) {
            None => true,
            Some(Display::Unavailable { .. }) => false,
            Some(Display::Ready { read_at, .. }) => {
                let stale =
                    read_at.is_none_or(|stamp| now.saturating_duration_since(stamp) >= refresh);
                stale && !busy
            }
        }
    }

    /// Keeps what reading `output` on `bus` gave. A display that was answering and fails keeps
    /// its last level and is asked again later; one that never answered stays unavailable.
    pub(super) fn record(&mut self, (output, bus, now): (&str, u32, Instant), reading: Reading) {
        let display = Display::after(reading, self.displays.get(output), (bus, now));
        self.displays.insert(output.to_string(), display);
    }

    /// The displays that answered, as backlights named after their bus under their output.
    pub(super) fn backlights(&self) -> Vec<Backlight> {
        self.displays
            .iter()
            .filter_map(|(output, display)| match display {
                Display::Ready {
                    bus, level, max, ..
                } => Some(
                    Backlight::new(
                        format!("{DEVICE_PREFIX}{bus}"),
                        u64::from(*level),
                        u64::from(*max),
                    )
                    .on_connector(Some(output.clone())),
                ),
                Display::Unavailable { .. } => None,
            })
            .collect()
    }

    /// Whether a display answered on `bus`.
    pub(super) fn is_ready(&self, bus: u32) -> bool {
        self.displays
            .values()
            .any(|display| matches!(display, Display::Ready { bus: own, .. } if *own == bus))
    }

    /// Takes `value` as the level of the display on `bus` at once and queues it to be written,
    /// replacing a value still waiting.
    pub(super) fn request(&mut self, bus: u32, value: u16) -> Worker {
        for (level, _) in self
            .displays
            .values_mut()
            .filter_map(|display| display.ready_on(bus))
        {
            *level = value;
        }
        self.pending.insert(bus, value);
        if self.writing.insert(bus) {
            Worker::Start
        } else {
            Worker::Running
        }
    }

    /// The value waiting for `bus`; with none, the worker is done and the bus is free.
    pub(super) fn take_pending(&mut self, bus: u32) -> Option<u16> {
        let value = self.pending.remove(&bus);
        if value.is_none() {
            self.writing.remove(&bus);
        }
        value
    }

    /// Marks the display on `bus` as not known, so it is read again.
    pub(super) fn invalidate(&mut self, bus: u32) {
        for (_, read_at) in self
            .displays
            .values_mut()
            .filter_map(|display| display.ready_on(bus))
        {
            *read_at = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    fn present(entries: &[(&str, u32)]) -> Vec<(String, u32)> {
        entries
            .iter()
            .map(|(output, bus)| (output.to_string(), *bus))
            .collect()
    }

    fn plan(cache: &mut DisplayCache, entries: &[(&str, u32)], now: Instant) -> Vec<String> {
        let due = cache.plan(&present(entries), (now, MINUTE));
        due.into_iter().map(|(output, _)| output).collect()
    }

    fn levels(cache: &DisplayCache) -> Vec<(String, u64, u64)> {
        let listed = cache.backlights();
        let level = |backlight: &Backlight| backlight.level_for(100);
        listed
            .iter()
            .map(|backlight| (backlight.name().to_string(), level(backlight), 0))
            .collect()
    }

    #[test]
    fn test_a_new_output_is_read_once_and_not_again_before_the_refresh() {
        let mut cache = DisplayCache::default();
        let start = Instant::now();
        assert_eq!(plan(&mut cache, &[("DP-1", 5)], start), ["DP-1"]);
        cache.record(("DP-1", 5, start), Ok((40, 100)));
        assert_eq!(
            plan(&mut cache, &[("DP-1", 5)], start + MINUTE / 2),
            Vec::<String>::new()
        );
        assert_eq!(plan(&mut cache, &[("DP-1", 5)], start + MINUTE), ["DP-1"]);
    }

    #[test]
    fn test_a_display_that_never_answered_is_not_asked_again_until_its_output_goes() {
        let mut cache = DisplayCache::default();
        let start = Instant::now();
        plan(&mut cache, &[("DP-1", 5)], start);
        cache.record(("DP-1", 5, start), Err(DdcError::Access("no".into())));
        assert_eq!(cache.backlights(), Vec::<Backlight>::new());
        assert_eq!(
            plan(&mut cache, &[("DP-1", 5)], start + MINUTE * 9),
            Vec::<String>::new()
        );
        assert_eq!(
            plan(&mut cache, &[], start + MINUTE * 9),
            Vec::<String>::new()
        );
        assert_eq!(
            plan(&mut cache, &[("DP-1", 5)], start + MINUTE * 9),
            ["DP-1"]
        );
    }

    #[test]
    fn test_a_zero_maximum_is_no_brightness() {
        let mut cache = DisplayCache::default();
        cache.record(("DP-1", 5, Instant::now()), Ok((0, 0)));
        assert_eq!(cache.backlights(), Vec::<Backlight>::new());
    }

    #[test]
    fn test_a_failed_refresh_keeps_the_last_level() {
        let mut cache = DisplayCache::default();
        let start = Instant::now();
        cache.record(("DP-1", 5, start), Ok((40, 100)));
        cache.record(("DP-1", 5, start), Err(DdcError::Unsupported("x".into())));
        assert_eq!(levels(&cache), [("ddc-5".to_string(), 100, 0)]);
        let kept = cache.backlights();
        assert_eq!(kept.first().map(Backlight::percent), Some(40));
    }

    #[test]
    fn test_a_moved_output_is_read_again() {
        let mut cache = DisplayCache::default();
        let start = Instant::now();
        cache.record(("DP-1", 5, start), Ok((40, 100)));
        assert_eq!(plan(&mut cache, &[("DP-1", 6)], start), ["DP-1"]);
    }

    #[test]
    fn test_a_request_sets_the_level_at_once_and_coalesces_to_the_latest() {
        let mut cache = DisplayCache::default();
        cache.record(("DP-1", 5, Instant::now()), Ok((40, 100)));
        assert_eq!(cache.request(5, 50), Worker::Start);
        assert_eq!(cache.request(5, 60), Worker::Running);
        assert_eq!(cache.backlights().first().map(Backlight::percent), Some(60));
        assert_eq!(cache.take_pending(5), Some(60));
        assert_eq!(cache.take_pending(5), None);
        assert_eq!(cache.request(5, 70), Worker::Start);
    }

    #[test]
    fn test_a_display_being_written_is_not_read() {
        let mut cache = DisplayCache::default();
        let start = Instant::now();
        cache.record(("DP-1", 5, start), Ok((40, 100)));
        cache.request(5, 50);
        assert_eq!(
            plan(&mut cache, &[("DP-1", 5)], start + MINUTE * 2),
            Vec::<String>::new()
        );
    }

    #[test]
    fn test_a_failed_write_makes_the_display_due_for_a_read() {
        let mut cache = DisplayCache::default();
        let start = Instant::now();
        cache.record(("DP-1", 5, start), Ok((40, 100)));
        cache.request(5, 50);
        cache.take_pending(5);
        cache.take_pending(5);
        cache.invalidate(5);
        assert_eq!(plan(&mut cache, &[("DP-1", 5)], start), ["DP-1"]);
        assert!(cache.is_ready(5));
        assert!(!cache.is_ready(6));
    }
}
