//! A slider keeps showing the value it was released or scrolled to until the data it reads is
//! refreshed, so no frame shows the old value again.
use cranky_primitives::MonitorId;
use cranky_render::vdom::domain::NodeRef;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// The longest a value is held when nothing refreshes the module.
pub(crate) const HOLD_LIMIT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
struct Held {
    node: NodeRef,
    fraction: f32,
    until: Instant,
}

/// The slider held on each monitor.
#[derive(Debug, Default)]
pub(crate) struct SliderHolds {
    held: HashMap<MonitorId, Held>,
}

impl SliderHolds {
    /// Holds a slider of `monitor`: which node, how far along its range and from when.
    pub(crate) fn hold(&mut self, monitor: MonitorId, slider: (NodeRef, f32, Instant)) {
        let (node, fraction, now) = slider;
        let held = Held {
            node,
            fraction,
            until: now.checked_add(HOLD_LIMIT).unwrap_or(now),
        };
        self.held.insert(monitor, held);
    }

    /// The slider held on `monitor` and how far along its range.
    pub(crate) fn held_on(&self, monitor: &MonitorId) -> Option<(NodeRef, f32)> {
        let held = self.held.get(monitor)?;
        Some((held.node.clone(), held.fraction))
    }

    /// Lets go of the slider of `monitor`.
    pub(crate) fn release(&mut self, monitor: &MonitorId) {
        self.held.remove(monitor);
    }

    /// Lets go of every slider.
    pub(crate) fn release_all(&mut self) {
        self.held.clear();
    }

    /// Forgets the sliders of every monitor not in `live`.
    pub(crate) fn retain_monitors(&mut self, live: &HashSet<MonitorId>) {
        self.held.retain(|id, _| live.contains(id));
    }

    /// When the next hold runs out.
    pub(crate) fn next_expiry(&self) -> Option<Instant> {
        self.held.values().map(|held| held.until).min()
    }

    /// Lets go of the sliders held past `now`; whether there was one.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let before = self.held.len();
        self.held.retain(|_, held| held.until > now);
        self.held.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranky_render::layout_engine::domain::{NodePath, SurfaceSpace};

    fn node() -> NodeRef {
        NodeRef::new(Vec::new(), NodePath::root_in(SurfaceSpace::Bar))
    }

    #[test]
    fn a_hold_runs_out_after_two_seconds_and_not_before() {
        let (mut holds, start) = (SliderHolds::default(), Instant::now());
        let monitor = MonitorId::new("DP-1");
        holds.hold(monitor.clone(), (node(), 0.5, start));
        let until = start.checked_add(HOLD_LIMIT).unwrap();
        assert_eq!(holds.next_expiry(), Some(until));
        let just_before = until.checked_sub(Duration::from_millis(1)).unwrap();
        assert!(!holds.expire(just_before));
        assert!(holds.held_on(&monitor).is_some());
        assert!(holds.expire(until));
        assert_eq!(holds.held_on(&monitor), None);
        assert_eq!(holds.next_expiry(), None);
    }
}
