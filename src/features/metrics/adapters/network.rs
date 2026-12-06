//! The network interfaces as sysinfo reads them, with the time between two refreshes and
//! whether each interface is virtual, so the bytes they move become per-second rates.
use crate::features::metrics::domain::{InterfaceTraffic, Link};
use std::path::Path;
use std::time::{Duration, Instant};
use sysinfo::Networks;

/// Where Linux lists the interfaces no hardware backs: loopback, bridges, veth pairs, tunnels.
const VIRTUAL_INTERFACES: &str = "/sys/devices/virtual/net";

/// sysinfo's interface counters and the time the latest refresh covers.
pub(super) struct NetworkReader {
    networks: Networks,
    refreshed_at: Instant,
    elapsed: Duration,
}

impl NetworkReader {
    /// The interfaces of this machine, with the clock starting now.
    pub(super) fn new() -> Self {
        Self {
            networks: Networks::new_with_refreshed_list(),
            refreshed_at: Instant::now(),
            elapsed: Duration::ZERO,
        }
    }

    /// Reads each interface's bytes since the previous refresh and the time that passed.
    pub(super) fn refresh(&mut self) {
        self.networks.refresh(true);
        let now = Instant::now();
        self.elapsed = now.saturating_duration_since(self.refreshed_at);
        self.refreshed_at = now;
    }

    /// The time the latest refresh's byte counts cover.
    pub(super) const fn elapsed(&self) -> Duration {
        self.elapsed
    }

    /// Each interface's name, link and bytes since the previous refresh.
    pub(super) fn traffic(&self) -> impl Iterator<Item = InterfaceTraffic> + '_ {
        let root = Path::new(VIRTUAL_INTERFACES);
        self.networks.iter().map(move |(name, data)| {
            let bytes = (data.transmitted(), data.received());
            InterfaceTraffic::new(name.as_str(), link_in(root, name), bytes)
        })
    }
}

/// `Virtual` when `virtual_root` lists the interface `name`, otherwise `Physical`.
fn link_in(virtual_root: &Path, name: &str) -> Link {
    if virtual_root.join(name).exists() {
        Link::Virtual
    } else {
        Link::Physical
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_an_interface_is_virtual_only_when_the_virtual_root_lists_it() {
        let root = std::env::temp_dir().join(format!("cranky-links-{}", std::process::id()));
        std::fs::create_dir_all(root.join("docker0")).unwrap();
        assert_eq!(link_in(&root, "docker0"), Link::Virtual);
        assert_eq!(link_in(&root, "wlan0"), Link::Physical);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn test_loopback_is_virtual_on_this_host() {
        let root = Path::new(VIRTUAL_INTERFACES);
        if root.exists() {
            assert_eq!(link_in(root, "lo"), Link::Virtual);
        }
    }

    #[test]
    fn test_refresh_measures_the_time_since_the_previous_refresh() {
        let mut reader = NetworkReader::new();
        std::thread::sleep(Duration::from_millis(20));
        reader.refresh();
        assert!(reader.elapsed() >= Duration::from_millis(20));
        let start = Instant::now();
        reader.refresh();
        reader.refresh();
        assert!(reader.elapsed() <= start.elapsed());
    }
}
