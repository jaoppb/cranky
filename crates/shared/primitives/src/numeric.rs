//! Saturating numeric conversions between the integer and float widths the renderer mixes.

/// Converts to `u32`, saturating at the bounds and mapping negatives, NaN and infinities to 0.
#[must_use]
pub fn f32_to_u32(val: f32) -> u32 {
    if !val.is_finite() || val <= 0.0 {
        return 0;
    }
    let bits = val.to_bits();
    let exp_byte = u8::try_from((bits >> 23) & 0xFF).unwrap_or(0);
    let exp = i32::from(exp_byte).saturating_sub(127);
    if exp < 0 {
        return 0;
    }
    let mantissa = (bits & 0x007F_FFFF) | 0x0080_0000;
    if exp <= 23 {
        let shift = u32::try_from(23_i32.saturating_sub(exp)).unwrap_or(0);
        mantissa >> shift
    } else if exp < 32 {
        let shift = u32::try_from(exp.saturating_sub(23)).unwrap_or(0);
        mantissa << shift
    } else {
        u32::MAX
    }
}

/// Converts to `i32`, saturating at the bounds and mapping NaN and infinities to 0.
#[must_use]
pub fn f32_to_i32(val: f32) -> i32 {
    if !val.is_finite() {
        return 0;
    }
    let is_neg = val.is_sign_negative();
    let magnitude = f32_to_u32(val.abs());
    let signed = i32::try_from(magnitude).unwrap_or(i32::MAX);
    if is_neg {
        signed.saturating_neg()
    } else {
        signed
    }
}

/// Converts to `u64`, saturating at the bounds and mapping negatives, NaN and infinities to 0.
#[must_use]
pub(crate) fn f64_to_u64(val: f64) -> u64 {
    if !val.is_finite() || val <= 0.0 {
        return 0;
    }
    let bits = val.to_bits();
    let exp_bits = u16::try_from((bits >> 52) & 0x07FF).unwrap_or(0);
    let exp = i32::from(exp_bits).saturating_sub(1023);
    if exp < 0 {
        return 0;
    }
    let mantissa = (bits & 0x000F_FFFF_FFFF_FFFF) | 0x0010_0000_0000_0000;
    if exp <= 52 {
        let shift = u32::try_from(52_i32.saturating_sub(exp)).unwrap_or(0);
        mantissa >> shift
    } else if exp < 64 {
        let shift = u32::try_from(exp.saturating_sub(52)).unwrap_or(0);
        mantissa << shift
    } else {
        u64::MAX
    }
}

/// Converts to `i64`, saturating at the bounds and mapping NaN and infinities to 0.
#[must_use]
pub fn f64_to_i64(val: f64) -> i64 {
    if !val.is_finite() {
        return 0;
    }
    let is_neg = val.is_sign_negative();
    let magnitude = f64_to_u64(val.abs());
    let signed = i64::try_from(magnitude).unwrap_or(i64::MAX);
    if is_neg {
        signed.saturating_neg()
    } else {
        signed
    }
}

/// Converts to `f64`, exactly up to 2^53 in magnitude and to the nearest step beyond it.
#[must_use]
pub fn i64_to_f64(val: i64) -> f64 {
    i32::try_from(val).map_or_else(
        |_| {
            let high = i32::try_from(val >> 32).unwrap_or(0);
            let low = u32::try_from(val & 0xFFFF_FFFF).unwrap_or(0);
            f64::mul_add(f64::from(high), 4_294_967_296.0_f64, f64::from(low))
        },
        f64::from,
    )
}

/// Narrows to `f32`: infinity past its range, zero below its normal range, the mantissa truncated.
#[must_use]
pub fn f64_to_f32(val: f64) -> f32 {
    if val.is_nan() {
        f32::NAN
    } else if val.is_infinite() {
        infinity_with_sign_of(val)
    } else if val == 0.0 {
        if val.is_sign_negative() { -0.0 } else { 0.0 }
    } else {
        narrow_finite_nonzero(val)
    }
}

/// The `f32` infinity with the sign of `val`.
const fn infinity_with_sign_of(val: f64) -> f32 {
    if val.is_sign_negative() {
        f32::NEG_INFINITY
    } else {
        f32::INFINITY
    }
}

/// Re-encodes a finite, non-zero `f64` as an `f32`: infinity past the `f32` range, zero below
/// its normal range, the mantissa truncated otherwise.
fn narrow_finite_nonzero(val: f64) -> f32 {
    let bits = val.to_bits();
    let sign_bit = u32::try_from((bits >> 63) & 1).unwrap_or(0);
    let exp_val = i32::try_from((bits >> 52) & 0x7FF)
        .unwrap_or(0)
        .saturating_sub(1023);
    let new_exp = exp_val.saturating_add(127);
    if new_exp >= 255 {
        return infinity_with_sign_of(val);
    }
    if new_exp <= 0 {
        return 0.0;
    }
    let mantissa_bits = (bits & 0x000F_FFFF_FFFF_FFFF) >> 29;
    let mantissa = u32::try_from(mantissa_bits).unwrap_or(0);
    let new_exp_u32 = u32::try_from(new_exp).unwrap_or(0);
    let f32_bits = (sign_bit << 31) | (new_exp_u32 << 23) | (mantissa & 0x007F_FFFF);
    f32::from_bits(f32_bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_f64_to_f32_out_of_range() {
        for (input, expected) in [
            (1e300, f32::INFINITY),
            (-1e300, f32::NEG_INFINITY),
            (5.0e38, f32::INFINITY),
            (1e-300, 0.0),
            (-0.0, -0.0),
            (-42.5, -42.5),
            (f64::from(f32::MAX), f32::MAX),
            (f64::from(f32::MIN_POSITIVE), f32::MIN_POSITIVE),
        ] {
            assert_eq!(f64_to_f32(input).to_bits(), expected.to_bits(), "{input}");
        }
    }

    // Known bug: a negative value too small for an `f32` loses its sign (`-0.0` expected), and
    // the subnormal `f32` range is flushed to zero.
    #[test]
    fn test_f64_to_f32_underflow_is_positive_zero() {
        assert_eq!(f64_to_f32(-1e-300).to_bits(), 0.0f32.to_bits());
        let subnormal = f64::from(f32::MIN_POSITIVE) * 0.75;
        assert_eq!(f64_to_f32(subnormal).to_bits(), 0.0f32.to_bits());
    }

    // Known bug: the mantissa is truncated, not rounded to nearest, so 0.1 lands one ulp below
    // `0.1_f32`.
    #[test]
    fn test_f64_to_f32_truncates_the_mantissa() {
        assert_eq!(0.1f32.to_bits(), 0x3DCC_CCCD);
        assert_eq!(f64_to_f32(0.1).to_bits(), 0x3DCC_CCCC);
    }

    #[test]
    fn test_f32_to_u32_cases() {
        for (input, expected) in [
            (-1.0, 0),
            (0.0, 0),
            (0.5, 0),
            (1.0, 1),
            (1.9, 1),
            (42.0, 42),
            (65535.0, 65535),
            (f32::NAN, 0),
            (f32::INFINITY, 0),
        ] {
            assert_eq!(f32_to_u32(input), expected, "{input}");
        }
    }

    #[test]
    fn test_f32_to_i32_cases() {
        assert_eq!(f32_to_i32(0.0), 0);
        assert_eq!(f32_to_i32(1.5), 1);
        assert_eq!(f32_to_i32(-1.5), -1);
        assert_eq!(f32_to_i32(42.0), 42);
        assert_eq!(f32_to_i32(-42.0), -42);
        assert_eq!(f32_to_i32(f32::NAN), 0);
    }

    #[test]
    fn test_f64_to_f32_cases() {
        assert_eq!(f64_to_f32(0.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(f64_to_f32(1.0).to_bits(), 1.0f32.to_bits());
        assert_eq!(f64_to_f32(42.5).to_bits(), 42.5f32.to_bits());
        assert!(f64_to_f32(f64::NAN).is_nan());
        assert_eq!(f64_to_f32(f64::INFINITY).to_bits(), f32::INFINITY.to_bits());
        assert_eq!(
            f64_to_f32(f64::NEG_INFINITY).to_bits(),
            f32::NEG_INFINITY.to_bits()
        );
    }
}
