// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Arbitrary-precision source conversions to primitive floating-point targets.

#[cfg(feature = "big-decimal")]
use bigdecimal::BigDecimal;
#[cfg(feature = "big-integer")]
use num_bigint::BigInt;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
use num_traits::FromPrimitive;
#[cfg(feature = "big-integer")]
use num_traits::ToPrimitive;

use crate::converter::DataConversionError;
use crate::converter::FloatRoundingPolicy;
use crate::converter::InvalidValueReason;
use crate::datatype::DataType;
#[cfg(feature = "big-decimal")]
use crate::numeric::decimal_float_text as shared_decimal_float_text;
#[cfg(feature = "big-integer")]
use crate::numeric::bigint_to_f64_nearest_even;

/// Converts an integer to a float under an explicit rounding policy.
///
/// [`FloatRoundingPolicy::NearestEven`] accepts finite IEEE rounding.
/// [`FloatRoundingPolicy::Exact`] additionally requires converting the result
/// back to reproduce `value`. Non-finite results are reported as out of range
/// using `from` and `to`.
///
/// # Parameters
///
/// * `value` - Arbitrary-precision integer to convert.
/// * `policy` - Exact or nearest-even float rounding policy.
/// * `from` - Source type retained in conversion errors.
/// * `to` - Target type retained in conversion errors.
///
/// # Returns
///
/// The finite `f64` representation.
///
/// # Errors
///
/// Returns a range error for overflow or a precision error when exact
/// conversion would round the integer.
#[cfg(feature = "big-integer")]
pub(super) fn bigint_to_f64(
    value: &BigInt,
    policy: FloatRoundingPolicy,
    from: DataType,
    to: DataType,
) -> Result<f64, DataConversionError> {
    let converted = bigint_to_f64_nearest_even(value).unwrap_or(f64::INFINITY);
    if !converted.is_finite() {
        return Err(DataConversionError::invalid(from, to, InvalidValueReason::OutOfRange));
    }
    if policy == FloatRoundingPolicy::Exact && BigInt::from_f64(converted).as_ref() != Some(value) {
        Err(DataConversionError::invalid(
            from,
            to,
            InvalidValueReason::PrecisionLoss,
        ))
    } else {
        Ok(converted)
    }
}

/// Converts an integer exactly or lossily to an `f32`.
///
/// # Parameters
///
/// * `value` - Arbitrary-precision integer to convert.
/// * `policy` - Exact or nearest-even float rounding policy.
/// * `from` - Source type retained in conversion errors.
/// * `to` - Target type retained in conversion errors.
///
/// # Returns
///
/// The finite `f32` representation.
///
/// # Errors
///
/// Returns a range error for overflow or a precision error when exact
/// conversion would round the integer.
#[cfg(feature = "big-integer")]
pub(super) fn bigint_to_f32(
    value: &BigInt,
    policy: FloatRoundingPolicy,
    from: DataType,
    to: DataType,
) -> Result<f32, DataConversionError> {
    if value.bits() > 128 {
        return Err(DataConversionError::invalid(from, to, InvalidValueReason::OutOfRange));
    }
    let converted = value.to_f32().unwrap_or(f32::INFINITY);
    if !converted.is_finite() {
        return Err(DataConversionError::invalid(from, to, InvalidValueReason::OutOfRange));
    }
    if policy == FloatRoundingPolicy::Exact && BigInt::from_f32(converted).as_ref() != Some(value) {
        Err(DataConversionError::invalid(
            from,
            to,
            InvalidValueReason::PrecisionLoss,
        ))
    } else {
        Ok(converted)
    }
}

/// Converts a decimal to a float under an explicit rounding policy.
///
/// [`FloatRoundingPolicy::NearestEven`] accepts finite IEEE rounding.
/// [`FloatRoundingPolicy::Exact`] additionally requires converting the result
/// back to reproduce `value`. Non-finite results are reported as out of range
/// using `from` and `to`.
///
/// # Parameters
///
/// * `value` - Arbitrary-precision decimal to convert.
/// * `policy` - Exact or nearest-even float rounding policy.
/// * `from` - Source type retained in conversion errors.
/// * `to` - Target type retained in conversion errors.
///
/// # Returns
///
/// The finite `f64` representation.
///
/// # Errors
///
/// Returns a range error for overflow or a precision error when exact
/// conversion would round the decimal.
#[cfg(feature = "big-decimal")]
pub(super) fn decimal_to_f64(
    value: &BigDecimal,
    policy: FloatRoundingPolicy,
    from: DataType,
    to: DataType,
) -> Result<f64, DataConversionError> {
    let converted = decimal_float_text(value)
        .parse::<f64>()
        .map_err(|_| DataConversionError::invalid(from, to, InvalidValueReason::OutOfRange))?;
    if !converted.is_finite() {
        return Err(DataConversionError::invalid(from, to, InvalidValueReason::OutOfRange));
    }
    if policy == FloatRoundingPolicy::Exact && BigDecimal::from_f64(converted).as_ref() != Some(value) {
        Err(DataConversionError::invalid(
            from,
            to,
            InvalidValueReason::PrecisionLoss,
        ))
    } else {
        Ok(converted)
    }
}

/// Converts a decimal exactly or lossily to an `f32`.
///
/// # Parameters
///
/// * `value` - Arbitrary-precision decimal to convert.
/// * `policy` - Exact or nearest-even float rounding policy.
/// * `from` - Source type retained in conversion errors.
/// * `to` - Target type retained in conversion errors.
///
/// # Returns
///
/// The finite `f32` representation.
///
/// # Errors
///
/// Returns a range error for overflow or a precision error when exact
/// conversion would round the decimal.
#[cfg(feature = "big-decimal")]
pub(super) fn decimal_to_f32(
    value: &BigDecimal,
    policy: FloatRoundingPolicy,
    from: DataType,
    to: DataType,
) -> Result<f32, DataConversionError> {
    let converted = decimal_float_text(value)
        .parse::<f32>()
        .map_err(|_| DataConversionError::invalid(from, to, InvalidValueReason::OutOfRange))?;
    if !converted.is_finite() {
        return Err(DataConversionError::invalid(from, to, InvalidValueReason::OutOfRange));
    }
    if policy == FloatRoundingPolicy::Exact && BigDecimal::from_f32(converted).as_ref() != Some(value) {
        Err(DataConversionError::invalid(
            from,
            to,
            InvalidValueReason::PrecisionLoss,
        ))
    } else {
        Ok(converted)
    }
}

/// Formats a decimal coefficient and scale as bounded-size float parser input.
///
/// # Parameters
///
/// * `value` - Decimal whose exact coefficient and scale are preserved.
///
/// # Returns
///
/// A coefficient-and-exponent string whose length depends on the coefficient
/// and exponent digits, not on the scale magnitude.
#[cfg(feature = "big-decimal")]
fn decimal_float_text(value: &BigDecimal) -> String {
    let (coefficient, scale) = value.as_bigint_and_scale();
    shared_decimal_float_text(&coefficient, scale)
}
