// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Correctly rounded, bounded projections of arbitrary-precision integers.

use num_bigint::BigInt;
use num_traits::ToPrimitive;
use num_traits::Zero;

/// Projects an integer to its nearest-even binary64 value without scanning or
/// copying the full magnitude.
///
/// # Parameters
///
/// * `value` - Integer to project.
///
/// # Returns
///
/// The rounded finite value, or `None` when rounding overflows to infinity.
pub(crate) fn bigint_to_f64_nearest_even(value: &BigInt) -> Option<f64> {
    let magnitude = value.magnitude();
    if value.is_zero() {
        return Some(0.0);
    }
    let bit_length = value.bits();
    if bit_length > 1024 {
        return None;
    }
    let negative = value.sign() == num_bigint::Sign::Minus;
    if bit_length <= 53 {
        let significand = magnitude.to_u64()?;
        let converted = significand as f64;
        return Some(if negative { -converted } else { converted });
    }

    let discarded_bits = bit_length - 53;
    let mut significand = (magnitude >> discarded_bits as usize).to_u64()?;
    let guard = magnitude.bit(discarded_bits - 1);
    let sticky = magnitude
        .trailing_zeros()
        .is_some_and(|zeros| zeros < discarded_bits - 1);
    if guard && (sticky || significand & 1 == 1) {
        significand += 1;
    }

    let mut exponent = bit_length - 1;
    if significand == (1_u64 << 53) {
        significand >>= 1;
        exponent += 1;
    }
    if exponent > 1023 {
        return None;
    }
    let encoded_exponent = (exponent + 1023) << 52;
    let fraction = significand & ((1_u64 << 52) - 1);
    let sign = u64::from(negative) << 63;
    Some(f64::from_bits(sign | encoded_exponent | fraction))
}
