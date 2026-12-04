// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Bounded, correctly rounded projections of arbitrary-precision decimals.

use num_bigint::BigInt;
use num_traits::Signed;
use num_traits::Zero;

/// Formats a decimal coefficient and scale as bounded-size float parser input.
///
/// # Parameters
///
/// * `coefficient` - Exact signed decimal coefficient.
/// * `scale` - Decimal scale, where the value is coefficient times `10^-scale`.
///
/// # Returns
///
/// A coefficient-and-exponent string whose length depends on the coefficient
/// and exponent digits, not on the scale magnitude.
pub(crate) fn decimal_float_text(coefficient: &BigInt, scale: i64) -> String {
    format!("{coefficient}e{}", -i128::from(scale))
}

/// Projects a decimal to its nearest-even binary64 value.
///
/// Wide integer bounds reject values that must overflow or round to zero
/// before constructing parser input. Remaining values use Rust's standard
/// decimal-to-binary64 parser, which performs correctly rounded conversion.
///
/// # Parameters
///
/// * `coefficient` - Exact signed decimal coefficient.
/// * `scale` - Decimal scale, where the value is coefficient times `10^-scale`.
///
/// # Returns
///
/// The finite projection, or `None` when its magnitude overflows binary64.
pub(crate) fn decimal_to_f64_projection(coefficient: &BigInt, scale: i64) -> Option<f64> {
    if coefficient.is_zero() {
        return Some(0.0);
    }

    let coefficient_bits = i128::from(coefficient.bits());
    let scale = i128::from(scale);

    // 10^100000 < 2^332193, so this is a conservative lower bound on
    // log2(|coefficient * 10^-scale|) for positive scales. For negative
    // scales, 10^k > 2^(3k) gives a conservative lower bound.
    let certainly_overflows = if scale > 0 {
        100_000 * (coefficient_bits - 1) - 332_193 * scale >= 100_000 * 1024
    } else if scale < 0 {
        coefficient_bits - 1 - 3 * scale >= 1024
    } else {
        coefficient_bits - 1 >= 1024
    };
    if certainly_overflows {
        return None;
    }

    // 10^100000 > 2^332192. Since |coefficient| < 2^bits, this upper bound
    // proves values below 2^-1075 round to signed zero. Keep the cutoff strict
    // enough that the halfway case is left to the correctly rounded parser.
    if scale > 0 && 100_000 * coefficient_bits - 332_192 * scale <= -100_000 * 1075 {
        return Some(if coefficient.is_negative() { -0.0 } else { 0.0 });
    }

    let converted = decimal_float_text(coefficient, i64::try_from(scale).ok()?)
        .parse::<f64>()
        .ok()?;
    converted.is_finite().then_some(converted)
}
