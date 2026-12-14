//! The rate of each counted network interface, as scripts see it in `signals.metrics.interfaces`.
use super::readings::{InterfaceTraffic, NetworkSpeed, per_second};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The bytes per second one interface sent and received.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceRate {
    name: String,
    tx: NetworkSpeed,
    rx: NetworkSpeed,
}

impl InterfaceRate {
    /// The interface's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The bytes per second it sent.
    #[must_use]
    pub const fn tx(&self) -> NetworkSpeed {
        self.tx
    }

    /// The bytes per second it received.
    #[must_use]
    pub const fn rx(&self) -> NetworkSpeed {
        self.rx
    }
}

/// The rate over `elapsed` of each interface of `traffic` that counts, the interfaces `listed`
/// when the user listed some and the physical ones otherwise, in the order given.
#[must_use]
pub fn interface_rates(
    traffic: impl IntoIterator<Item = InterfaceTraffic>,
    listed: Option<&[String]>,
    elapsed: Duration,
) -> Vec<InterfaceRate> {
    traffic
        .into_iter()
        .filter(|interface| interface.counts(listed))
        .map(|interface| {
            let (sent, received) = interface.bytes();
            InterfaceRate {
                name: interface.name().to_string(),
                tx: NetworkSpeed::new(per_second(sent, elapsed)),
                rx: NetworkSpeed::new(per_second(received, elapsed)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::metrics::Link;

    fn laptop() -> Vec<InterfaceTraffic> {
        vec![
            InterfaceTraffic::new("wlan0", Link::Physical, (1000, 4000)),
            InterfaceTraffic::new("lo", Link::Virtual, (50_000, 50_000)),
            InterfaceTraffic::new("eth0", Link::Physical, (10, 20)),
        ]
    }

    #[test]
    fn test_rates_list_each_physical_interface_per_second() {
        let rates = interface_rates(laptop(), None, Duration::from_secs(2));
        let shown: Vec<_> = rates
            .iter()
            .map(|rate| (rate.name(), rate.tx().value(), rate.rx().value()))
            .collect();
        assert_eq!(shown, [("wlan0", 500, 2000), ("eth0", 5, 10)]);
    }

    #[test]
    fn test_listed_interfaces_replace_the_physical_filter() {
        let listed = ["lo".to_string()];
        let rates = interface_rates(laptop(), Some(&listed), Duration::from_secs(1));
        let names: Vec<_> = rates.iter().map(InterfaceRate::name).collect();
        assert_eq!(names, ["lo"]);
    }

    #[test]
    fn test_no_elapsed_time_gives_zero_rates() {
        let rates = interface_rates(laptop(), None, Duration::ZERO);
        assert!(rates.iter().all(|rate| rate.tx().value() == 0));
    }
}
