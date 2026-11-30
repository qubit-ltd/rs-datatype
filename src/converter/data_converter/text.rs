// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Textual and temporal conversion implementations.

use std::borrow::Cow;

#[cfg(feature = "time")]
use time::Date;
#[cfg(feature = "time")]
use time::PrimitiveDateTime;
#[cfg(feature = "time")]
use time::Time;
#[cfg(feature = "time")]
use time::UtcDateTime;
#[cfg(feature = "time")]
use time::format_description::well_known::Rfc3339;
#[cfg(feature = "time")]
use time::macros::format_description;
#[cfg(feature = "url")]
use url::Url;

use super::DataConverter;
use super::duration::duration_text_parts;
#[cfg(feature = "json")]
use super::internal::CanonicalStringMap;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
use super::internal::check_big_number_output;
use super::string_source::normalize;
#[cfg(feature = "url")]
use super::structured::check_structured_text_limit;
use crate::converter::BuiltinDataConversionTarget;
use crate::converter::ConversionContext;
use crate::converter::ConversionStringWriter;
use crate::converter::DataConversionError;
#[cfg(feature = "json")]
use crate::converter::DataFormat;
use crate::converter::InvalidValueReason;
use crate::datatype::DataType;

/// Formats a UTC instant as canonical RFC 3339 text with a `+00:00` offset.
///
/// Fractional seconds are included only when nonzero, with nanosecond
/// precision preserved.
///
/// # Parameters
///
/// * `value` - UTC instant to format.
#[cfg(feature = "time")]
fn format_utc_instant(value: UtcDateTime) -> String {
    let format = if value.nanosecond() == 0 {
        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]")
    } else {
        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond]")
    };
    let mut output = value.format(format).expect("UTC instant format is valid");
    output.push_str("+00:00");
    output
}

/// Rejects temporal years outside the canonical four-digit range.
///
/// # Parameters
///
/// * `source` - Source value used to construct a conversion error.
/// * `year` - Calendar year to validate.
///
/// # Errors
///
/// Returns an out-of-range conversion error when `year` is outside `0..=9999`.
#[cfg(feature = "time")]
#[inline]
fn validate_canonical_temporal_year(source: &DataConverter<'_>, year: i32) -> Result<(), DataConversionError> {
    if (0..=9_999).contains(&year) {
        Ok(())
    } else {
        Err(source.invalid(DataType::String, InvalidValueReason::OutOfRange))
    }
}

/// Formats source variants whose canonical string form is their `Display`
/// representation.
///
/// Sources requiring normalization, validation, or structured conversion are
/// left to the target implementation.
///
/// # Parameters
///
/// * `source` - Borrowed source representation to inspect.
///
/// # Returns
///
/// Returns `Ok(true)` after writing a directly displayable source, `Ok(false)`
/// when another conversion path must handle it, or a resource-limit error when
/// writing exceeds the output budget.
fn format_display_source(
    source: &DataConverter<'_>,
    writer: &mut ConversionStringWriter<'_>,
) -> Result<bool, DataConversionError> {
    match source {
        DataConverter::Bool(value) => writer.write_display(value).map(|()| true),
        DataConverter::Char(value) => writer.write_display(value).map(|()| true),
        DataConverter::Int8(value) => writer.write_display(value).map(|()| true),
        DataConverter::Int16(value) => writer.write_display(value).map(|()| true),
        DataConverter::Int32(value) => writer.write_display(value).map(|()| true),
        DataConverter::Int64(value) => writer.write_display(value).map(|()| true),
        DataConverter::Int128(value) => writer.write_display(value).map(|()| true),
        DataConverter::UInt8(value) => writer.write_display(value).map(|()| true),
        DataConverter::UInt16(value) => writer.write_display(value).map(|()| true),
        DataConverter::UInt32(value) => writer.write_display(value).map(|()| true),
        DataConverter::UInt64(value) => writer.write_display(value).map(|()| true),
        DataConverter::UInt128(value) => writer.write_display(value).map(|()| true),
        DataConverter::Float32(value) => writer.write_display(value).map(|()| true),
        DataConverter::Float64(value) => writer.write_display(value).map(|()| true),
        #[cfg(feature = "big-integer")]
        DataConverter::BigInteger(value) => writer.write_display(value).map(|()| true),
        #[cfg(feature = "big-decimal")]
        DataConverter::BigDecimal(value) => writer.write_display(value).map(|()| true),
        #[cfg(feature = "url")]
        DataConverter::Url(value) => writer.write_display(value).map(|()| true),
        #[cfg(feature = "json")]
        DataConverter::Json(value) => writer.write_display(value).map(|()| true),
        _ => Ok(false),
    }
}

/// Reports whether a source can be rendered directly through `Display`.
///
/// # Parameters
///
/// * `source` - Borrowed source representation to inspect.
///
/// # Returns
///
/// `true` when the source has a canonical direct display representation;
/// otherwise, `false` when conversion requires normalization or validation.
#[must_use]
fn is_display_source(source: &DataConverter<'_>) -> bool {
    match source {
        DataConverter::Bool(_)
        | DataConverter::Char(_)
        | DataConverter::Int8(_)
        | DataConverter::Int16(_)
        | DataConverter::Int32(_)
        | DataConverter::Int64(_)
        | DataConverter::Int128(_)
        | DataConverter::UInt8(_)
        | DataConverter::UInt16(_)
        | DataConverter::UInt32(_)
        | DataConverter::UInt64(_)
        | DataConverter::UInt128(_)
        | DataConverter::Float32(_)
        | DataConverter::Float64(_) => true,
        #[cfg(feature = "big-integer")]
        DataConverter::BigInteger(_) => true,
        #[cfg(feature = "big-decimal")]
        DataConverter::BigDecimal(_) => true,
        #[cfg(feature = "url")]
        DataConverter::Url(_) => true,
        #[cfg(feature = "json")]
        DataConverter::Json(_) => true,
        _ => false,
    }
}

/// Converts serialized JSON bytes into a UTF-8 String result.
///
/// # Parameters
///
/// * `from` - Runtime source type retained in the error.
/// * `bytes` - Serialized JSON bytes to decode as UTF-8.
///
/// # Returns
///
/// The decoded string when the bytes are valid UTF-8.
///
/// # Errors
///
/// Returns a JSON serialization invalid-value error when the bytes are not
/// valid UTF-8.
#[cfg(feature = "json")]
fn json_bytes_to_string(from: DataType, bytes: Vec<u8>) -> Result<String, DataConversionError> {
    String::from_utf8(bytes).map_err(|_| {
        DataConversionError::invalid(
            from,
            DataType::String,
            InvalidValueReason::Serialization {
                format: DataFormat::Json,
            },
        )
    })
}

impl BuiltinDataConversionTarget for char {
    /// Converts a borrowed runtime value to one Unicode scalar value.
    ///
    /// # Parameters
    ///
    /// * `source` - Borrowed runtime value to convert.
    /// * `context` - Shared conversion session supplying string normalization
    ///   policies for this target conversion.
    ///
    /// # Returns
    ///
    /// The source character or the only scalar in normalized string input.
    ///
    /// # Errors
    ///
    /// Returns a missing, unsupported, normalization, or invalid-syntax error.
    fn convert_from(
        source: &DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        let options = context.policy();
        match source {
            DataConverter::Char(value) => Ok(*value),
            DataConverter::String(value) => {
                let value = normalize(value, options, DataType::Char)?;
                let mut chars = value.chars();
                match (chars.next(), chars.next()) {
                    (Some(value), None) => Ok(value),
                    _ => Err(source.invalid(
                        DataType::Char,
                        InvalidValueReason::InvalidSyntax {
                            expected: "one Unicode scalar value",
                        },
                    )),
                }
            }
            DataConverter::Unset(_) => Err(source.missing(DataType::Char)),
            _ => Err(source.unsupported(DataType::Char)),
        }
    }
}

impl BuiltinDataConversionTarget for String {
    /// Formats a borrowed runtime value as canonical text.
    ///
    /// # Parameters
    ///
    /// * `source` - Borrowed runtime value to format.
    /// * `context` - Shared conversion session binding formatting policies,
    ///   structured limits, and output budget to this target conversion.
    ///
    /// # Returns
    ///
    /// The canonical string representation.
    ///
    /// # Errors
    ///
    /// Returns a missing, unsupported, normalization, range, precision, or
    /// serialization error as applicable to the source.
    fn convert_from(
        source: &DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        let options = context.policy();
        #[cfg(feature = "json")]
        if let DataConverter::Json(value) = source {
            return context
                .encode_json(value.as_ref())
                .and_then(|bytes| json_bytes_to_string(source.data_type(), bytes));
        }
        if let DataConverter::String(value) = source {
            let normalized = normalize(value, options, DataType::String)?;
            return context.write_string(|writer| writer.write_str(normalized));
        }
        if is_display_source(source) {
            #[cfg(any(feature = "big-integer", feature = "big-decimal"))]
            check_big_number_output(source, context)?;
            return context.write_string(|writer| format_display_source(source, writer).map(|_| ()));
        }
        match source {
            DataConverter::Unset(_) => Err(source.missing(DataType::String)),
            #[cfg(feature = "time")]
            DataConverter::Date(value) => {
                validate_canonical_temporal_year(source, value.year())?;
                context.write_string(|writer| {
                    writer.write_str(
                        &value
                            .format(format_description!("[year]-[month]-[day]"))
                            .expect("date format is valid"),
                    )
                })
            }
            #[cfg(feature = "time")]
            DataConverter::Time(value) => {
                let format = if value.nanosecond() == 0 {
                    format_description!("[hour]:[minute]:[second]")
                } else {
                    format_description!("[hour]:[minute]:[second].[subsecond]")
                };
                context.write_string(|writer| writer.write_str(&value.format(format).expect("time format is valid")))
            }
            #[cfg(feature = "time")]
            DataConverter::DateTime(value) => {
                validate_canonical_temporal_year(source, value.year())?;
                context.write_string(|writer| {
                    let format = if value.nanosecond() == 0 {
                        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]")
                    } else {
                        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond]")
                    };
                    writer.write_str(&value.format(format).expect("datetime format is valid"))
                })
            }
            #[cfg(feature = "time")]
            DataConverter::Instant(value) => {
                validate_canonical_temporal_year(source, value.year())?;
                context.write_string(|writer| writer.write_str(&format_utc_instant(*value)))
            }
            DataConverter::Duration(value) => {
                let (units, suffix) = duration_text_parts(*value, options)?;
                context.write_string(|writer| match suffix {
                    Some(suffix) => writer.write_fmt(format_args!("{units}{suffix}")),
                    None => writer.write_display(&units),
                })
            }
            #[cfg(feature = "json")]
            DataConverter::StringMap(value) => {
                context
                    .limits()
                    .structured()
                    .max_map_entries_limit()
                    .check_usize(value.len())
                    .map_err(|error| {
                        DataConversionError::measured_limit(source.data_type(), DataType::String, error)
                    })?;
                context
                    .encode_json(&CanonicalStringMap { value })
                    .and_then(|bytes| json_bytes_to_string(source.data_type(), bytes))
            }
            #[cfg(not(feature = "json"))]
            DataConverter::StringMap(_) => Err(source.unsupported(DataType::String)),
            _ => Err(source.unsupported(DataType::String)),
        }
    }

    /// Converts an owned source while reusing unchanged string storage.
    ///
    /// # Parameters
    ///
    /// * `source` - Runtime source representation consumed by this conversion.
    /// * `context` - Shared conversion session supplying string policies and
    ///   output budget for the target conversion.
    fn convert_owned(
        source: DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        if let DataConverter::String(value) = source {
            let normalized = normalize(value.as_ref(), context.policy(), DataType::String)?;
            if normalized.len() == value.len() {
                return match value {
                    Cow::Borrowed(value) => context.write_string(|writer| writer.write_str(value)),
                    Cow::Owned(value) => {
                        context.admit_output_bytes(value.len())?;
                        Ok(value)
                    }
                };
            }
            return context.write_string(|writer| writer.write_str(normalized));
        }
        #[cfg(feature = "url")]
        if let DataConverter::Url(value) = source {
            return match value {
                Cow::Borrowed(value) => context.write_string(|writer| writer.write_str(value.as_str())),
                Cow::Owned(value) => {
                    context.admit_output_bytes(value.as_str().len())?;
                    Ok(value.into())
                }
            };
        }
        Self::convert_from(&source, context)
    }
}

/// Implements a canonical temporal target from text or an identical source.
#[cfg(feature = "time")]
macro_rules! impl_text_or_copy_target {
    ($target:ty, $variant:ident, $data_type:expr, $format:literal, $parser:expr) => {
        impl BuiltinDataConversionTarget for $target {
            /// Converts a borrowed runtime value to the canonical temporal
            /// target.
            ///
            /// # Parameters
            ///
            /// * `source` - Borrowed runtime value to convert.
            /// * `context` - Shared conversion session supplying temporal string
            ///   policies for this target conversion.
            ///
            /// # Returns
            ///
            /// The parsed or copied temporal value.
            ///
            /// # Errors
            ///
            /// Returns a missing, unsupported, normalization, or canonical
            /// temporal-syntax error.
            fn convert_from(
                source: &DataConverter<'_>,
                context: &mut ConversionContext<'_, '_>,
            ) -> Result<Self, DataConversionError> {
                let options = context.policy();
                match source {
                    DataConverter::$variant(value) => Ok(*value),
                    DataConverter::String(value) => {
                        let value = normalize(value, options, $data_type)?;
                        match ($parser)(value) {
                            Some(value) => Ok(value),
                            None => Err(source.invalid(
                                $data_type,
                                InvalidValueReason::InvalidSyntax { expected: $format },
                            )),
                        }
                    }
                    DataConverter::Unset(_) => Err(source.missing($data_type)),
                    _ => Err(source.unsupported($data_type)),
                }
            }
        }
    };
}

/// Reports whether a value has the canonical `YYYY-MM-DD` byte shape.
///
/// # Parameters
///
/// * `value` - Candidate date text.
///
/// # Returns
///
/// `true` when every field contains only ASCII digits and both separators are
/// in their canonical positions.
#[cfg(feature = "time")]
#[must_use]
fn has_canonical_date_shape(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[..4]
            .iter()
            .chain(bytes[5..7].iter())
            .chain(bytes[8..].iter())
            .all(u8::is_ascii_digit)
}

/// Reports whether a value has the canonical `HH:MM:SS` byte shape.
///
/// # Parameters
///
/// * `value` - Candidate whole-second time text.
///
/// # Returns
///
/// `true` when every field contains only ASCII digits and both separators are
/// in their canonical positions.
#[cfg(feature = "time")]
#[must_use]
fn has_canonical_time_shape(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 8
        && bytes[2] == b':'
        && bytes[5] == b':'
        && bytes[..2]
            .iter()
            .chain(bytes[3..5].iter())
            .chain(bytes[6..].iter())
            .all(u8::is_ascii_digit)
}

/// Parses the canonical date grammar without alternate padding.
///
/// # Parameters
///
/// * `value` - Date text to parse without normalization.
///
/// # Returns
///
/// `Some` for a valid ten-byte `YYYY-MM-DD` value, otherwise `None`.
#[cfg(feature = "time")]
#[inline]
fn parse_date(value: &str) -> Option<Date> {
    if !has_canonical_date_shape(value) {
        return None;
    }
    Date::parse(value, format_description!("[year]-[month]-[day]")).ok()
}

/// Parses a canonical time with at most nine fractional digits.
///
/// # Parameters
///
/// * `value` - Time text to parse without normalization.
///
/// # Returns
///
/// `Some` for `HH:MM:SS` with an optional non-empty fraction of at most nine
/// digits, otherwise `None`.
#[cfg(feature = "time")]
fn parse_time(value: &str) -> Option<Time> {
    let (whole, fraction) = value
        .split_once('.')
        .map_or((value, None), |(whole, fraction)| (whole, Some(fraction)));
    if !has_canonical_time_shape(whole)
        || fraction.is_some_and(|fraction| {
            fraction.is_empty() || fraction.len() > 9 || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    let format = if fraction.is_some() {
        format_description!("[hour]:[minute]:[second].[subsecond]")
    } else {
        format_description!("[hour]:[minute]:[second]")
    };
    Time::parse(value, format).ok()
}

/// Parses a canonical local date-time with a required `T` separator.
///
/// # Parameters
///
/// * `value` - Local date-time text to parse without normalization.
///
/// # Returns
///
/// `Some` when canonical date and time components form a valid local
/// date-time, otherwise `None`.
#[cfg(feature = "time")]
#[inline]
fn parse_datetime(value: &str) -> Option<PrimitiveDateTime> {
    let (date, time) = value.split_once('T')?;
    Some(PrimitiveDateTime::new(parse_date(date)?, parse_time(time)?))
}

/// Parses an RFC 3339 instant while enforcing the crate's canonical text
/// contract.
///
/// # Parameters
///
/// * `value` - Timestamp text with an explicit UTC designator or numeric
///   offset.
///
/// # Returns
///
/// A UTC instant for valid timestamp text with at most nine fractional second
/// digits and a canonical four-digit UTC year.
///
/// # Errors
///
/// Returns `InvalidSyntax` for malformed text, leap seconds, or excess
/// fractional precision, and `OutOfRange` when UTC normalization leaves years
/// `0..=9999`.
#[cfg(feature = "time")]
fn parse_instant(value: &str) -> Result<UtcDateTime, InvalidValueReason> {
    let bytes = value.as_bytes();
    let invalid_syntax = || InvalidValueReason::InvalidSyntax {
        expected: "RFC 3339 timestamp with offset and at most nine fractional digits",
    };
    if bytes.len() < 20
        || !bytes.is_ascii()
        || !bytes[..4].iter().all(u8::is_ascii_digit)
        || bytes[4] != b'-'
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || bytes[7] != b'-'
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
        || !matches!(bytes[10], b'T' | b't' | b' ')
        || !bytes[11..13].iter().all(u8::is_ascii_digit)
        || bytes[13] != b':'
        || !bytes[14..16].iter().all(u8::is_ascii_digit)
        || bytes[16] != b':'
        || !bytes[17..19].iter().all(u8::is_ascii_digit)
        || &bytes[17..19] == b"60"
    {
        return Err(invalid_syntax());
    }

    let mut suffix_start = 19;
    if bytes.get(suffix_start) == Some(&b'.') {
        suffix_start += 1;
        let fraction_end = bytes[suffix_start..]
            .iter()
            .position(|byte| !byte.is_ascii_digit())
            .map_or(bytes.len(), |offset| suffix_start + offset);
        let fraction_len = fraction_end - suffix_start;
        if !(1..=9).contains(&fraction_len) {
            return Err(invalid_syntax());
        }
        suffix_start = fraction_end;
    }

    let suffix = &bytes[suffix_start..];
    let has_utc_designator = matches!(suffix, b"Z" | b"z");
    let has_numeric_offset = suffix.len() == 6
        && matches!(suffix[0], b'+' | b'-')
        && suffix[1..3].iter().all(u8::is_ascii_digit)
        && suffix[3] == b':'
        && suffix[4..6].iter().all(u8::is_ascii_digit);
    if !has_utc_designator && !has_numeric_offset {
        return Err(invalid_syntax());
    }

    // `time` 0.3.55's RFC 3339 parser normalizes with the panicking
    // `OffsetDateTime::to_utc` internally. Preflight UTC year-boundary
    // crossings after validating the local calendar and clock without an offset.
    if has_numeric_offset && suffix[0] == b'-' {
        let local_hour = (bytes[11] - b'0') * 10 + (bytes[12] - b'0');
        let local_minute = (bytes[14] - b'0') * 10 + (bytes[15] - b'0');
        let offset_hour = (suffix[1] - b'0') * 10 + (suffix[2] - b'0');
        let offset_minute = (suffix[4] - b'0') * 10 + (suffix[5] - b'0');
        if offset_hour <= 23 && offset_minute <= 59 {
            let mut local_text = bytes[..suffix_start].to_vec();
            local_text.push(b'Z');
            let local_text = String::from_utf8(local_text).expect("timestamp shape is ASCII");
            let local = UtcDateTime::parse(&local_text, &Rfc3339).map_err(|_| invalid_syntax())?;
            let local_seconds = u32::from(local_hour) * 3_600
                + u32::from(local_minute) * 60
                + u32::from(bytes[17] - b'0') * 10
                + u32::from(bytes[18] - b'0');
            let offset_seconds = u32::from(offset_hour) * 3_600 + u32::from(offset_minute) * 60;
            if local.year() == 9_999 && &bytes[5..10] == b"12-31" && local_seconds + offset_seconds >= 86_400 {
                return Err(InvalidValueReason::OutOfRange);
            }
        }
    }
    if has_numeric_offset && suffix[0] == b'+' {
        let local_hour = (bytes[11] - b'0') * 10 + (bytes[12] - b'0');
        let local_minute = (bytes[14] - b'0') * 10 + (bytes[15] - b'0');
        let offset_hour = (suffix[1] - b'0') * 10 + (suffix[2] - b'0');
        let offset_minute = (suffix[4] - b'0') * 10 + (suffix[5] - b'0');
        if offset_hour <= 23 && offset_minute <= 59 {
            let mut local_text = bytes[..suffix_start].to_vec();
            local_text.push(b'Z');
            let local_text = String::from_utf8(local_text).expect("timestamp shape is ASCII");
            let local = UtcDateTime::parse(&local_text, &Rfc3339).map_err(|_| invalid_syntax())?;
            let local_seconds = u32::from(local_hour) * 3_600
                + u32::from(local_minute) * 60
                + u32::from(bytes[17] - b'0') * 10
                + u32::from(bytes[18] - b'0');
            let offset_seconds = u32::from(offset_hour) * 3_600 + u32::from(offset_minute) * 60;
            if local.year() == 0 && &bytes[5..10] == b"01-01" && local_seconds < offset_seconds {
                return Err(InvalidValueReason::OutOfRange);
            }
        }
    }

    let mut canonical = bytes.to_vec();
    canonical[10] = b'T';
    if canonical.last() == Some(&b'z') {
        *canonical.last_mut().expect("non-empty timestamp") = b'Z';
    }
    let canonical = String::from_utf8(canonical).expect("timestamp shape is ASCII");
    let parsed = time::OffsetDateTime::parse(&canonical, &Rfc3339).map_err(|_| invalid_syntax())?;
    let utc = parsed.checked_to_utc().ok_or(InvalidValueReason::OutOfRange)?;
    if !(0..=9_999).contains(&utc.year()) {
        return Err(InvalidValueReason::OutOfRange);
    }
    Ok(utc)
}

#[cfg(feature = "time")]
impl_text_or_copy_target!(Date, Date, DataType::Date, "YYYY-MM-DD", parse_date);
#[cfg(feature = "time")]
impl_text_or_copy_target!(Time, Time, DataType::Time, "HH:MM:SS[.fraction]", parse_time);
#[cfg(feature = "time")]
impl_text_or_copy_target!(
    PrimitiveDateTime,
    DateTime,
    DataType::DateTime,
    "YYYY-MM-DDTHH:MM:SS[.fraction]",
    parse_datetime
);

#[cfg(feature = "time")]
impl BuiltinDataConversionTarget for UtcDateTime {
    /// Converts a borrowed runtime value to a UTC instant.
    ///
    /// # Parameters
    ///
    /// * `source` - Borrowed runtime value to convert.
    /// * `context` - Shared conversion session supplying temporal string
    ///   policies for this target conversion.
    ///
    /// # Returns
    ///
    /// The copied instant or parsed RFC 3339 value normalized to UTC.
    ///
    /// # Errors
    ///
    /// Accepts RFC 3339 text with `T`, `t`, or one ASCII space, an explicit
    /// `Z/z` or `±HH:MM` offset, and at most nine fractional digits. Leap
    /// seconds are syntax errors; UTC years outside `0..=9999` are out of
    /// range regardless of the `time/large-dates` feature.
    ///
    /// Returns a missing, unsupported, normalization, syntax, or range error.
    fn convert_from(
        source: &DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        let options = context.policy();
        match source {
            DataConverter::Instant(value) => Ok(*value),
            DataConverter::String(value) => {
                let value = normalize(value, options, DataType::Instant)?;
                parse_instant(value).map_err(|reason| source.invalid(DataType::Instant, reason))
            }
            DataConverter::Unset(_) => Err(source.missing(DataType::Instant)),
            _ => Err(source.unsupported(DataType::Instant)),
        }
    }
}

#[cfg(feature = "url")]
impl BuiltinDataConversionTarget for Url {
    /// Converts a borrowed runtime value to a URL.
    ///
    /// # Parameters
    ///
    /// * `source` - Borrowed runtime value to convert.
    /// * `context` - Shared conversion session binding string policies and
    ///   structured text limits to this target conversion.
    ///
    /// # Returns
    ///
    /// A cloned URL or one parsed from normalized string input.
    ///
    /// # Errors
    ///
    /// Returns a missing, unsupported, normalization, text-limit, or URL syntax
    /// error.
    fn convert_from(
        source: &DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        let options = context.policy();
        let limits = context.limits();
        match source {
            DataConverter::Url(value) => Ok(value.as_ref().clone()),
            DataConverter::String(value) => {
                let value = normalize(value, options, DataType::Url)?;
                check_structured_text_limit(value, DataType::String, DataType::Url, limits.structured())?;
                match Url::parse(value) {
                    Ok(value) => Ok(value),
                    Err(_) => Err(source.invalid(
                        DataType::Url,
                        InvalidValueReason::InvalidSyntax {
                            expected: "absolute URL",
                        },
                    )),
                }
            }
            DataConverter::Unset(_) => Err(source.missing(DataType::Url)),
            _ => Err(source.unsupported(DataType::Url)),
        }
    }

    /// Converts a runtime value to a URL, consuming it when possible.
    ///
    /// # Parameters
    ///
    /// * `source` - Runtime value to consume.
    /// * `context` - Shared conversion session binding string policies and
    ///   structured text limits to this target conversion.
    ///
    /// # Returns
    ///
    /// The converted URL; an owned URL reuses its storage.
    ///
    /// # Errors
    ///
    /// Returns the same conversion errors as [`Self::convert_from`].
    #[inline]
    fn convert_owned(
        source: DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        match source {
            DataConverter::Url(value) => Ok(value.into_owned()),
            source => Self::convert_from(&source, context),
        }
    }
}
