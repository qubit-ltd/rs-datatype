// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Textual numeric syntax parsing.

#[cfg(feature = "big-decimal")]
use std::str::FromStr;

#[cfg(feature = "big-decimal")]
use bigdecimal::BigDecimal;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
use num_bigint::BigInt;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
use qubit_budget::BudgetError;
use qubit_budget::MeasuredBudgetError;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
use qubit_budget::Observation;

use super::super::super::string_source::normalize;
#[cfg(feature = "big-decimal")]
use super::parsed_number::ParsedNumber;
use crate::converter::ConversionPolicy;
use crate::converter::DataConversionError;
use crate::converter::FractionalToIntegerPolicy;
use crate::converter::InvalidValueReason;
use crate::converter::NumericConversionLimits;
use crate::datatype::DataType;

/// Normalizes numeric text and enforces its configured byte limit.
///
/// # Type Parameters
///
/// * `'a` - Lifetime of the returned slice borrowed from `value`.
///
/// # Parameters
///
/// * `value` - Raw textual source.
/// * `options` - String and numeric conversion options.
/// * `limits` - Numeric text byte limit applied after normalization.
/// * `to` - Numeric target type retained in conversion errors.
///
/// # Returns
///
/// The normalized source text within the configured byte limit.
///
/// # Errors
///
/// Returns a normalization error or a numeric-text resource limit error.
#[inline]
pub(super) fn normalize_numeric_text<'a>(
    value: &'a str,
    options: &ConversionPolicy,
    limits: &NumericConversionLimits,
    to: DataType,
) -> Result<&'a str, DataConversionError> {
    let value = normalize(value, options, to)?;
    check_numeric_text_limit(value, limits, to)?;
    Ok(value)
}

/// Enforces the configured normalized numeric text byte limit.
///
/// # Parameters
///
/// * `value` - Normalized numeric text whose byte length is checked.
/// * `limits` - Numeric resource limits used to check the normalized text byte
///   count.
/// * `to` - Target type retained in a limit error.
///
/// # Returns
///
/// `Ok(())` when the text is within the configured limit.
///
/// # Errors
///
/// Returns a numeric-text budget error when `value` exceeds the configured
/// maximum.
#[inline]
pub(in crate::converter::data_converter) fn check_numeric_text_limit(
    value: &str,
    limits: &NumericConversionLimits,
    to: DataType,
) -> Result<(), DataConversionError> {
    limits.text().check(value).map_err(|error| match error {
        MeasuredBudgetError::Budget(error) => DataConversionError::limit_exceeded(DataType::String, to, error),
        MeasuredBudgetError::Quantity { resource, source } => {
            DataConversionError::quantity(DataType::String, to, resource, source)
        }
    })
}

/// Parses a normalized number without selecting a target primitive first.
///
/// # Parameters
///
/// * `value` - Normalized numeric text to parse.
/// * `to` - Target context used to select syntax diagnostics.
///
/// # Returns
///
/// An exact integer or decimal representation, or a non-finite marker.
///
/// # Errors
///
/// Returns an invalid-value [`DataConversionError`] for invalid numeric text.
#[cfg(feature = "big-decimal")]
pub(super) fn parse_number(value: &str, to: DataType) -> Result<ParsedNumber, DataConversionError> {
    if let Some(value) = parse_non_finite_number(value) {
        return Ok(value);
    }
    if is_integer_syntax(value) {
        let negative = value.starts_with('-');
        let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
        let integer = BigInt::parse_bytes(digits.as_bytes(), 10).ok_or_else(|| invalid_numeric_syntax(to))?;
        return Ok(ParsedNumber::Integer(if negative { -integer } else { integer }));
    }
    if has_misplaced_mantissa_sign(value) {
        return Err(invalid_numeric_syntax(to));
    }
    match BigDecimal::from_str(value) {
        Ok(value) => Ok(ParsedNumber::Decimal(value)),
        Err(_) => Err(DataConversionError::invalid(
            DataType::String,
            to,
            InvalidValueReason::InvalidSyntax {
                expected: numeric_syntax(to),
            },
        )),
    }
}

/// Reports whether a decimal mantissa contains a sign after its optional
/// leading sign.
///
/// # Parameters
///
/// * `value` - Decimal text to inspect for an extra mantissa sign.
///
/// # Returns
///
/// `true` when the mantissa contains a sign after its optional leading sign.
#[cfg(feature = "big-decimal")]
fn has_misplaced_mantissa_sign(value: &str) -> bool {
    let mantissa = value.split_once(['e', 'E']).map_or(value, |(mantissa, _)| mantissa);
    let unsigned_mantissa = mantissa.strip_prefix(['+', '-']).unwrap_or(mantissa);
    unsigned_mantissa.bytes().any(|byte| matches!(byte, b'+' | b'-'))
}

/// Parses a case-insensitive non-finite numeric spelling.
///
/// # Parameters
///
/// * `value` - Normalized numeric text to inspect.
///
/// # Returns
///
/// The corresponding non-finite marker, or `None` when `value` is not a
/// supported non-finite spelling.
#[cfg(feature = "big-decimal")]
fn parse_non_finite_number(value: &str) -> Option<ParsedNumber> {
    if value.eq_ignore_ascii_case("nan") {
        Some(ParsedNumber::NaN)
    } else if value.eq_ignore_ascii_case("inf")
        || value.eq_ignore_ascii_case("+inf")
        || value.eq_ignore_ascii_case("infinity")
        || value.eq_ignore_ascii_case("+infinity")
    {
        Some(ParsedNumber::PositiveInfinity)
    } else if value.eq_ignore_ascii_case("-inf") || value.eq_ignore_ascii_case("-infinity") {
        Some(ParsedNumber::NegativeInfinity)
    } else {
        None
    }
}

/// Tests whether text uses the canonical integer grammar.
///
/// # Parameters
///
/// * `value` - Text to validate without normalization.
///
/// # Returns
///
/// `true` for one or more ASCII digits with an optional leading sign.
#[must_use]
pub(in crate::converter::data_converter) fn is_integer_syntax(value: &str) -> bool {
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// Returns the stable syntax label for a numeric target.
///
/// # Parameters
///
/// * `to` - Numeric target whose grammar should be described.
///
/// # Returns
///
/// A static, source-value-free syntax label for invalid-syntax errors.
#[must_use]
#[inline]
fn numeric_syntax(to: DataType) -> &'static str {
    match to {
        DataType::BigDecimal => "decimal number with optional exponent",
        DataType::Float32 | DataType::Float64 => "number",
        _ => "integer",
    }
}

/// Creates a contextual invalid numeric syntax error.
///
/// # Parameters
///
/// * `to` - Target type and grammar used by the diagnostic.
///
/// # Returns
///
/// A source-value-free invalid-syntax conversion error.
#[inline]
pub(super) fn invalid_numeric_syntax(to: DataType) -> DataConversionError {
    DataConversionError::invalid(
        DataType::String,
        to,
        InvalidValueReason::InvalidSyntax {
            expected: numeric_syntax(to),
        },
    )
}

/// Reports whether text explicitly names a non-finite value.
///
/// # Parameters
///
/// * `value` - Text to compare with supported non-finite names.
///
/// # Returns
///
/// `true` for a case-insensitive NaN or infinity spelling.
#[must_use]
fn is_explicit_non_finite(value: &str) -> bool {
    ["nan", "inf", "+inf", "-inf", "infinity", "+infinity", "-infinity"]
        .iter()
        .any(|candidate| value.eq_ignore_ascii_case(candidate))
}

/// Splits an optional leading sign from numeric text.
///
/// # Parameters
///
/// * `value` - Numeric text whose optional sign should be removed.
///
/// # Returns
///
/// Whether the sign is negative and the unsigned remainder.
#[must_use]
#[inline]
fn split_sign(value: &str) -> (bool, &str) {
    match value.as_bytes().first() {
        Some(b'-') => (true, &value[1..]),
        Some(b'+') => (false, &value[1..]),
        _ => (false, value),
    }
}

/// Splits and validates an optional decimal exponent.
///
/// Exponents outside `i64` saturate toward the matching bound so later range
/// checks can reject them without allocating an exponent-sized buffer.
///
/// # Parameters
///
/// * `value` - Unsigned numeric text.
/// * `to` - Target type used in syntax errors.
///
/// # Returns
///
/// The mantissa text and signed base-ten exponent.
///
/// # Errors
///
/// Returns an invalid-syntax error when the exponent is missing or malformed.
fn split_exponent(value: &str, to: DataType) -> Result<(&str, i64), DataConversionError> {
    let Some(index) = value.bytes().position(|byte| matches!(byte, b'e' | b'E')) else {
        return Ok((value, 0));
    };
    let mantissa = &value[..index];
    let exponent_text = &value[index + 1..];
    let digits = exponent_text.strip_prefix(['+', '-']).unwrap_or(exponent_text);
    if digits.is_empty() || digits.bytes().any(|byte| !byte.is_ascii_digit()) {
        return Err(invalid_numeric_syntax(to));
    }
    let exponent = match exponent_text.parse::<i64>() {
        Ok(exponent) => exponent,
        Err(_) if exponent_text.starts_with('-') => i64::MIN,
        Err(_) => i64::MAX,
    };
    Ok((mantissa, exponent))
}

/// Validates a decimal mantissa and counts its digits.
///
/// # Parameters
///
/// * `mantissa` - Mantissa without a sign or exponent.
/// * `to` - Target type used in syntax errors.
///
/// # Returns
///
/// The total number of digits and the number following the decimal point.
///
/// # Errors
///
/// Returns an invalid-syntax error for an empty mantissa, repeated decimal
/// points, non-digit characters, or a mantissa without digits.
fn analyze_mantissa(mantissa: &str, to: DataType) -> Result<(usize, usize), DataConversionError> {
    if mantissa.is_empty() {
        return Err(invalid_numeric_syntax(to));
    }
    let mut digit_count = 0usize;
    let mut decimal_seen = false;
    let mut fractional_digits = 0usize;
    for byte in mantissa.bytes() {
        match byte {
            b'0'..=b'9' => {
                digit_count += 1;
                if decimal_seen {
                    fractional_digits += 1;
                }
            }
            b'.' if !decimal_seen => decimal_seen = true,
            _ => return Err(invalid_numeric_syntax(to)),
        }
    }
    if digit_count == 0 {
        return Err(invalid_numeric_syntax(to));
    }
    Ok((digit_count, fractional_digits))
}

/// Reports whether the fractional portion contains a non-zero digit.
///
/// # Parameters
///
/// * `mantissa` - Validated mantissa text.
/// * `integer_digit_count` - Number of flattened digits before the effective
///   decimal point.
/// * `decimal_position` - Effective decimal point position after applying the
///   exponent.
///
/// # Returns
///
/// `true` when truncating the effective fractional portion loses information.
#[must_use]
fn fractional_part_is_non_zero(mantissa: &str, integer_digit_count: usize, decimal_position: i128) -> bool {
    for (digit_index, byte) in mantissa.bytes().filter(u8::is_ascii_digit).enumerate() {
        if (decimal_position <= 0 || digit_index >= integer_digit_count) && byte != b'0' {
            return true;
        }
    }
    false
}

/// Accumulates the effective integer digits into a `u128` magnitude.
///
/// # Parameters
///
/// * `mantissa` - Validated mantissa text.
/// * `integer_digit_count` - Number of flattened digits to consume.
/// * `to` - Target type used in range errors.
///
/// # Returns
///
/// The parsed unsigned magnitude.
///
/// # Errors
///
/// Returns an out-of-range error when the magnitude exceeds `u128`.
fn parse_integer_magnitude(
    mantissa: &str,
    integer_digit_count: usize,
    to: DataType,
) -> Result<u128, DataConversionError> {
    let mut magnitude = 0u128;
    for byte in mantissa.bytes().filter(u8::is_ascii_digit).take(integer_digit_count) {
        magnitude = magnitude
            .checked_mul(10)
            .and_then(|value| value.checked_add(u128::from(byte - b'0')))
            .ok_or(DataConversionError::invalid(
                DataType::String,
                to,
                InvalidValueReason::OutOfRange,
            ))?;
    }
    Ok(magnitude)
}

/// Parses decimal text into a platform-independent integer intermediate.
///
/// Reject mode rejects a non-zero fractional part. Truncate mode discards it
/// toward zero. Exponents are processed structurally, so extreme values are
/// rejected without allocating an exponent-sized buffer.
///
/// # Parameters
///
/// * `value` - Normalized decimal text to parse.
/// * `policy` - Fractional-value conversion policy.
/// * `to` - Target type retained in conversion errors.
///
/// # Returns
///
/// The sign and `u128` magnitude of the parsed integer.
///
/// # Errors
///
/// Returns a syntax, non-finite, precision-loss, or range error associated
/// with `to` when the input cannot be converted under `policy`.
pub(super) fn parse_text_integer(
    value: &str,
    policy: FractionalToIntegerPolicy,
    to: DataType,
) -> Result<(bool, u128), DataConversionError> {
    if is_explicit_non_finite(value) {
        return Err(DataConversionError::invalid(
            DataType::String,
            to,
            InvalidValueReason::NonFinite,
        ));
    }

    let (negative, unsigned) = split_sign(value);
    if unsigned.is_empty() {
        return Err(invalid_numeric_syntax(to));
    }
    let (mantissa, exponent) = split_exponent(unsigned, to)?;
    let (digit_count, fractional_digits) = analyze_mantissa(mantissa, to)?;
    let decimal_position = (digit_count - fractional_digits) as i128 + i128::from(exponent);
    let integer_digit_count = if decimal_position <= 0 {
        0
    } else {
        usize::try_from(decimal_position).unwrap_or(usize::MAX).min(digit_count)
    };
    if policy == FractionalToIntegerPolicy::Reject
        && fractional_part_is_non_zero(mantissa, integer_digit_count, decimal_position)
    {
        return Err(DataConversionError::invalid(
            DataType::String,
            to,
            InvalidValueReason::PrecisionLoss,
        ));
    }

    let mut magnitude = parse_integer_magnitude(mantissa, integer_digit_count, to)?;
    if decimal_position > digit_count as i128 && magnitude != 0 {
        let zero_count = u32::try_from(decimal_position - digit_count as i128)
            .map_err(|_| DataConversionError::invalid(DataType::String, to, InvalidValueReason::OutOfRange))?;
        let multiplier = 10u128.checked_pow(zero_count).ok_or(DataConversionError::invalid(
            DataType::String,
            to,
            InvalidValueReason::OutOfRange,
        ))?;
        magnitude = magnitude.checked_mul(multiplier).ok_or(DataConversionError::invalid(
            DataType::String,
            to,
            InvalidValueReason::OutOfRange,
        ))?;
    }

    Ok((negative && magnitude != 0, magnitude))
}

/// Parses decimal text into an arbitrary-precision integer.
///
/// Reject mode rejects a non-zero fractional part. Truncate mode discards it
/// toward zero. Exponents are processed structurally and the resulting
/// allocation is capped to prevent compact inputs from causing unbounded
/// memory growth.
///
/// # Parameters
///
/// * `value` - Normalized decimal text to parse.
/// * `policy` - Fractional-value conversion policy.
/// * `maximum_digits` - Maximum decimal digits in the materialized result.
/// * `to` - Target type retained in conversion errors.
///
/// # Returns
///
/// The parsed arbitrary-precision integer.
///
/// # Errors
///
/// Returns a syntax, non-finite, precision-loss, resource-limit, or range error
/// associated with `to` when the input cannot be converted under `policy` and
/// `maximum_digits`.
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
pub(super) fn parse_text_bigint(
    value: &str,
    policy: FractionalToIntegerPolicy,
    maximum_digits: u64,
    to: DataType,
) -> Result<BigInt, DataConversionError> {
    if is_explicit_non_finite(value) {
        return Err(DataConversionError::invalid(
            DataType::String,
            to,
            InvalidValueReason::NonFinite,
        ));
    }
    let (negative, unsigned) = split_sign(value);
    if unsigned.is_empty() {
        return Err(invalid_numeric_syntax(to));
    }
    let (mantissa, exponent) = split_exponent(unsigned, to)?;
    let (digit_count, fractional_digits) = analyze_mantissa(mantissa, to)?;
    let decimal_position = (digit_count - fractional_digits) as i128 + i128::from(exponent);
    let integer_digit_count = if decimal_position <= 0 {
        0
    } else {
        usize::try_from(decimal_position).unwrap_or(usize::MAX).min(digit_count)
    };
    if policy == FractionalToIntegerPolicy::Reject
        && fractional_part_is_non_zero(mantissa, integer_digit_count, decimal_position)
    {
        return Err(DataConversionError::invalid(
            DataType::String,
            to,
            InvalidValueReason::PrecisionLoss,
        ));
    }
    let appended_zeros = decimal_position.saturating_sub(digit_count as i128).max(0);
    let first_non_zero = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .take(integer_digit_count)
        .position(|digit| digit != b'0');
    let result_digits = first_non_zero.map_or(0_i128, |index| (integer_digit_count - index) as i128 + appended_zeros);
    if result_digits > i128::from(maximum_digits) {
        return Err(DataConversionError::limit_exceeded(
            DataType::String,
            to,
            BudgetError::LimitExceeded {
                resource: crate::converter::ConversionResource::BigIntegerDigits,
                observed: Observation::Exact(u64::try_from(result_digits).unwrap()),
                maximum: maximum_digits,
            },
        ));
    }
    let Some(first_non_zero) = first_non_zero else {
        return Ok(BigInt::from(0_u8));
    };
    let digits = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .take(integer_digit_count)
        .skip(first_non_zero)
        .collect::<Vec<_>>();
    let mut integer = BigInt::parse_bytes(&digits, 10).ok_or_else(|| invalid_numeric_syntax(to))?;
    if appended_zeros > 0 && integer != BigInt::from(0_u8) {
        let exponent = u32::try_from(appended_zeros)
            .map_err(|_| DataConversionError::invalid(DataType::String, to, InvalidValueReason::OutOfRange))?;
        integer *= BigInt::from(10_u8).pow(exponent);
    }
    Ok(if negative { -integer } else { integer })
}
