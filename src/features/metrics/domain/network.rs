//! Turning the bytes each network interface moved since the previous sample into per-second
//! rates, counting only the interfaces the user wants.
use super::command::NetworkMetrics;
use super::types::NetworkSpeed;
use std::time::Duration;

/// Whether an interface is backed by hardware or made up by the kernel (loopback, bridges,
/// container pairs, tunnels), whose traffic already crosses a physical one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Link {
    Physical,
    Virtual,
}

/// The bytes one interface sent and received since the previous sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InterfaceTraffic {
    name: String,
    link: Link,
    sent: u64,
    received: u64,
}

impl InterfaceTraffic {
    #[must_use]
    pub(crate) fn new(name: impl Into<String>, link: Link, (sent, received): (u64, u64)) -> Self {
        Self {
            name: name.into(),
            link,
            sent,
            received,
        }
    }

    /// Whether this interface counts: it is one of `listed` when the user listed interfaces,
    /// otherwise it is physical.
    fn counts(&self, listed: Option<&[String]>) -> bool {
        listed.map_or(self.link == Link::Physical, |names| {
            names.contains(&self.name)
        })
    }
}

/// The bytes per second the counted interfaces of `traffic` sent and received over `elapsed`,
/// each total saturating at `u64::MAX`.
#[must_use]
pub(crate) fn network_rates(
    traffic: impl IntoIterator<Item = InterfaceTraffic>,
    listed: Option<&[String]>,
    elapsed: Duration,
) -> NetworkMetrics {
    let (sent, received) = traffic
        .into_iter()
        .filter(|interface| interface.counts(listed))
        .fold((0_u64, 0_u64), |(sent, received), interface| {
            (
                sent.saturating_add(interface.sent),
                received.saturating_add(interface.received),
            )
        });
    NetworkMetrics::new(
        NetworkSpeed::new(per_second(sent, elapsed)),
        NetworkSpeed::new(per_second(received, elapsed)),
    )
}

/// `bytes` moved over `elapsed` as bytes per second, 0 when no time elapsed and `u64::MAX`
/// when the rate does not fit.
fn per_second(bytes: u64, elapsed: Duration) -> u64 {
    u128::from(bytes)
        .saturating_mul(1_000_000)
        .checked_div(elapsed.as_micros())
        .map_or(0, |rate| u64::try_from(rate).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `(sent, received)` rates of `traffic` over `elapsed`, counting `listed`.
    fn rates(
        traffic: &[InterfaceTraffic],
        listed: Option<&[String]>,
        elapsed: Duration,
    ) -> (u64, u64) {
        let metrics = network_rates(traffic.iter().cloned(), listed, elapsed);
        (metrics.tx().value(), metrics.rx().value())
    }

    /// A Wi-Fi card, the loopback and a container bridge that relays some of the Wi-Fi traffic.
    fn laptop() -> [InterfaceTraffic; 3] {
        [
            InterfaceTraffic::new("wlan0", Link::Physical, (1000, 4000)),
            InterfaceTraffic::new("lo", Link::Virtual, (50_000, 50_000)),
            InterfaceTraffic::new("docker0", Link::Virtual, (300, 700)),
        ]
    }

    #[test]
    fn test_only_physical_interfaces_count_by_default() {
        let second = Duration::from_secs(1);
        assert_eq!(rates(&laptop(), None, second), (1000, 4000));
    }

    #[test]
    fn test_listed_interfaces_replace_the_default_filter() {
        let listed = ["docker0".to_string(), "lo".to_string()];
        let second = Duration::from_secs(1);
        assert_eq!(rates(&laptop(), Some(&listed), second), (50_300, 50_700));
        let unknown = ["eth9".to_string()];
        assert_eq!(rates(&laptop(), Some(&unknown), second), (0, 0));
    }

    #[test]
    fn test_rates_divide_by_the_elapsed_time() {
        let laptop = laptop();
        assert_eq!(
            rates(&laptop, None, Duration::from_millis(500)),
            (2000, 8000)
        );
        assert_eq!(rates(&laptop, None, Duration::from_secs(4)), (250, 1000));
        assert_eq!(
            rates(&laptop, None, Duration::from_millis(1250)),
            (800, 3200)
        );
    }

    #[test]
    fn test_no_elapsed_time_gives_zero_and_huge_rates_saturate() {
        assert_eq!(rates(&laptop(), None, Duration::ZERO), (0, 0));
        let flood = [
            InterfaceTraffic::new("eth0", Link::Physical, (u64::MAX, 1)),
            InterfaceTraffic::new("eth1", Link::Physical, (1, 2)),
        ];
        let tiny = Duration::from_micros(1);
        assert_eq!(rates(&flood, None, tiny), (u64::MAX, 3_000_000));
    }
}
