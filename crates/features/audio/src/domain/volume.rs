//! Protocol volumes and the percentages modules see.

/// The protocol volume that is 100 percent of a device's norm.
const NORM: u64 = 0x10000;

/// Half of [`NORM`], added before dividing to round to the nearest percent.
const HALF_NORM: u64 = 0x8000;

/// The volume of the channels, averaged and rounded to a percentage of the norm; 0 with no
/// channel. It may be over 100.
#[must_use]
pub fn percent(channels: &[u32]) -> u32 {
    let sum = channels
        .iter()
        .fold(0_u64, |sum, raw| sum.saturating_add(u64::from(*raw)));
    let count = u64::try_from(channels.len()).unwrap_or(u64::MAX);
    let average = sum.checked_div(count).unwrap_or(0);
    let rounded = average.saturating_mul(100).saturating_add(HALF_NORM);
    u32::try_from(rounded.checked_div(NORM).unwrap_or(0)).unwrap_or(u32::MAX)
}

/// The protocol volume of `percent` of the norm, rounded to the nearest.
#[must_use]
pub fn raw(percent: u32) -> u32 {
    let scaled = u64::from(percent).saturating_mul(NORM).saturating_add(50);
    u32::try_from(scaled.checked_div(100).unwrap_or(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_the_norm_and_fractions_of_it_are_percentages() {
        for (volume, expected) in [(0x10000, 100), (0x8000, 50), (0x14CCD, 130), (0, 0)] {
            assert_eq!(percent(&[volume]), expected, "{volume:#x}");
        }
    }

    #[test]
    fn test_a_percentage_is_rounded_to_the_nearest() {
        // 0x0148 is 0.50 percent and 0x0147 is 0.499.
        assert_eq!(percent(&[0x0148]), 1);
        assert_eq!(percent(&[0x0147]), 0);
    }

    #[test]
    fn test_channels_are_averaged_and_no_channel_is_silence() {
        assert_eq!(percent(&[raw(40), raw(60)]), 50);
        assert_eq!(percent(&[]), 0);
    }

    #[test]
    fn test_a_percentage_goes_back_to_the_protocol_volume() {
        for wanted in [0, 1, 40, 100, 130] {
            assert_eq!(percent(&[raw(wanted)]), wanted);
        }
        assert_eq!(raw(100), 0x10000);
    }
}
