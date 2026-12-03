// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Textual and temporal conversion tests.

use std::collections::HashMap;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
use std::str::FromStr;
use std::time::Duration;

#[cfg(feature = "big-decimal")]
use bigdecimal::BigDecimal;
#[cfg(feature = "big-integer")]
use num_bigint::BigInt;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionPolicy;
#[cfg(feature = "time")]
use qubit_datatype::ConversionSession;
use qubit_datatype::DataConversionError;
use qubit_datatype::DataConverter;
#[cfg(feature = "time")]
use qubit_datatype::DataConverters;
use qubit_datatype::DataType;
use qubit_datatype::InvalidValueReason;
#[cfg(feature = "time")]
use qubit_datatype::ScalarStringDataConverters;
use qubit_datatype::StringConversionPolicy;
use qubit_datatype::converter::DataConversionErrorKind;
#[cfg(feature = "time")]
use time::Date;
#[cfg(feature = "time")]
use time::PrimitiveDateTime;
#[cfg(feature = "time")]
use time::Time;
#[cfg(feature = "time")]
use time::UtcDateTime;
#[cfg(feature = "url")]
use url::Url;

/// Assert an invalid-syntax error with exact source and target types.
fn assert_invalid_syntax<T>(result: Result<T, DataConversionError>, to: DataType, expected: &'static str) {
    let matches_expected = matches!(
        &result,
        Err(error) if error.from_type() == Some(DataType::String)
            && error.to_type() == to
            && matches!(
                error.reason(),
                Some(InvalidValueReason::InvalidSyntax {
                expected: actual_expected }) if *actual_expected == expected
    )
    );
    assert!(matches_expected, "unexpected result: {:?}", result.err());
}

/// Asserts that rich-value formatting rejected a non-canonical year.
///
/// # Parameters
///
/// * `result` - String conversion result to inspect.
/// * `from` - Expected temporal source type.
#[cfg(feature = "time")]
fn assert_non_canonical_year_rejected(result: Result<String, DataConversionError>, from: DataType) {
    assert_eq!(
        result,
        Err(DataConversionError::invalid(
            from,
            DataType::String,
            InvalidValueReason::OutOfRange,
        )),
    );
}

/// Test the canonical textual formats for rich target types.
#[test]
fn test_data_converter_canonical_char_without_optional_features() {
    assert_eq!(
        DataConverter::from("汉")
            .to::<char>()
            .expect("one Unicode scalar should parse"),
        '汉',
    );
}

#[test]
#[cfg(feature = "time")]
fn test_data_converter_canonical_temporal_text_formats() {
    for boundary in ["0000-01-01", "9999-12-31"] {
        let date = DataConverter::from(boundary)
            .to::<Date>()
            .expect("canonical boundary date should parse");
        assert_eq!(DataConverter::from(date).to::<String>(), Ok(boundary.to_owned()));
    }
    for invalid in ["2026-02-30", "2026-13-01", "10000-01-01", "-001-01-01"] {
        assert!(DataConverter::from(invalid).to::<Date>().is_err(), "{invalid}");
    }
    assert_eq!(
        DataConverter::from("2026-07-12")
            .to::<Date>()
            .expect("canonical date should parse"),
        Date::from_calendar_date(2026, time::Month::July, 12).expect("test date should be valid"),
    );
    assert_eq!(
        DataConverter::from("10:11:12.123456789")
            .to::<Time>()
            .expect("canonical time should parse"),
        Time::from_hms_nano(10, 11, 12, 123_456_789).expect("test time should be valid"),
    );
    assert_eq!(
        DataConverter::from("2026-07-12T10:11:12")
            .to::<PrimitiveDateTime>()
            .expect("canonical local datetime should parse"),
        PrimitiveDateTime::new(
            Date::from_calendar_date(2026, time::Month::July, 12).expect("test date should be valid"),
            Time::from_hms(10, 11, 12).expect("test time should be valid"),
        ),
    );
    assert_eq!(
        DataConverter::from("2026-07-12T18:11:12+08:00")
            .to::<UtcDateTime>()
            .expect("RFC 3339 instant should parse"),
        UtcDateTime::parse("2026-07-12T10:11:12Z", &time::format_description::well_known::Rfc3339)
            .expect("canonical UTC instant should parse"),
    );
}

#[test]
#[cfg(feature = "time")]
fn test_temporal_text_length_boundaries() {
    let time = "10:11:12.123456789";
    let datetime = "2026-07-12T10:11:12.123456789";
    let instant = "2026-07-12T10:11:12.123456789+01:30";
    assert_eq!(time.len(), 18);
    assert_eq!(datetime.len(), 29);
    assert_eq!(instant.len(), 35);
    assert!(DataConverter::from(time).to::<Time>().is_ok());
    assert!(DataConverter::from(datetime).to::<PrimitiveDateTime>().is_ok());
    assert!(DataConverter::from(instant).to::<UtcDateTime>().is_ok());

    for (text, to) in [
        (format!("{time}0"), DataType::Time),
        (format!("{time}{}", "0".repeat(4_096)), DataType::Time),
        (format!("{datetime}0"), DataType::DateTime),
        (format!("{datetime}{}", "0".repeat(4_096)), DataType::DateTime),
        (format!("{instant}0"), DataType::Instant),
        (format!("{instant}{}", "0".repeat(4_096)), DataType::Instant),
    ] {
        let result = match to {
            DataType::Time => DataConverter::from(text.as_str()).to::<Time>().map(|_| ()),
            DataType::DateTime => DataConverter::from(text.as_str()).to::<PrimitiveDateTime>().map(|_| ()),
            DataType::Instant => DataConverter::from(text.as_str()).to::<UtcDateTime>().map(|_| ()),
            _ => unreachable!(),
        };
        assert!(
            matches!(result, Err(ref error) if error.kind() == DataConversionErrorKind::InvalidValue
                && error.to_type() == to
                && matches!(error.reason(), Some(InvalidValueReason::InvalidSyntax { .. }))),
            "unexpected result for {to:?} text of length {}: {result:?}",
            text.len(),
        );
    }

    for (text, to) in [
        (format!(" {time} \n"), DataType::Time),
        (format!(" {datetime} \n"), DataType::DateTime),
        (format!(" {instant} \n"), DataType::Instant),
    ] {
        let strict = ConversionPolicy::default();
        let friendly = ConversionPolicy::env_friendly();
        match to {
            DataType::Time => {
                assert!(
                    DataConverter::from(text.as_str())
                        .to_with::<Time>(&strict, ConversionLimits::default_ref())
                        .is_err()
                );
                assert!(
                    DataConverter::from(text.as_str())
                        .to_with::<Time>(&friendly, ConversionLimits::default_ref())
                        .is_ok()
                );
            }
            DataType::DateTime => {
                assert!(
                    DataConverter::from(text.as_str())
                        .to_with::<PrimitiveDateTime>(&strict, ConversionLimits::default_ref())
                        .is_err()
                );
                assert!(
                    DataConverter::from(text.as_str())
                        .to_with::<PrimitiveDateTime>(&friendly, ConversionLimits::default_ref())
                        .is_ok()
                );
            }
            DataType::Instant => {
                assert!(
                    DataConverter::from(text.as_str())
                        .to_with::<UtcDateTime>(&strict, ConversionLimits::default_ref())
                        .is_err()
                );
                assert!(
                    DataConverter::from(text.as_str())
                        .to_with::<UtcDateTime>(&friendly, ConversionLimits::default_ref())
                        .is_ok()
                );
            }
            _ => unreachable!(),
        }
    }

    let policy = ConversionPolicy::env_friendly();
    let mut session = ConversionSession::new(&policy, ConversionLimits::default_ref());
    let padded_time = format!(" {time} \n");
    let padded_datetime = format!(" {datetime} \n");
    let padded_instant = format!(" {instant} \n");
    assert!(
        DataConverter::from(padded_time.as_str())
            .to_in::<Time>(&mut session)
            .is_ok()
    );
    assert!(
        DataConverter::from(padded_datetime.as_str())
            .to_in::<PrimitiveDateTime>(&mut session)
            .is_ok()
    );
    assert!(
        DataConverter::from(padded_instant.as_str())
            .to_in::<UtcDateTime>(&mut session)
            .is_ok()
    );
    assert_eq!(session.items_used(), 3);
    assert_eq!(
        session.input_bytes_used(),
        (padded_time.len() + padded_datetime.len() + padded_instant.len()) as u64,
    );
}

#[test]
#[cfg(feature = "time")]
fn test_instant_fraction_precision_boundary() {
    let profiles = [
        ConversionPolicy::default(),
        ConversionPolicy::lossy(),
        ConversionPolicy::env_friendly(),
    ];
    let accepted = [
        ("2026-07-12T10:11:12Z", 0),
        ("2026-07-12T10:11:12.1Z", 100_000_000),
        ("2026-07-12T10:11:12.123456789Z", 123_456_789),
        ("2026-07-12T18:11:12.123456789+08:00", 123_456_789),
        ("2026-07-12T08:11:12.123456789-02:00", 123_456_789),
    ];
    for (text, nanos) in accepted {
        for policy in &profiles {
            for converted in [
                DataConverter::from(text)
                    .to_with::<UtcDateTime>(policy, ConversionLimits::default_ref())
                    .expect("up to nine fractional digits should parse"),
                DataConverter::from(text)
                    .into_target_with::<UtcDateTime>(policy, ConversionLimits::default_ref())
                    .expect("consuming parse should accept up to nine fractional digits"),
            ] {
                assert_eq!(converted.nanosecond(), nanos, "{text}");
            }
        }
    }

    let canonical = UtcDateTime::parse(
        "2026-07-12T10:11:12.123456789Z",
        &time::format_description::well_known::Rfc3339,
    )
    .expect("canonical UTC instant should parse");
    for offset_text in [
        "2026-07-12T18:11:12.123456789+08:00",
        "2026-07-12T08:11:12.123456789-02:00",
    ] {
        assert_eq!(
            DataConverter::from(offset_text).to::<UtcDateTime>(),
            Ok(canonical),
            "offset must normalize to the same UTC instant: {offset_text}",
        );
    }

    let rejected = [
        "2026-07-12T10:11:12.1234567899Z",
        "2026-07-12T10:11:12.1234567890Z",
        "2026-07-12T10:11:12.0000000000Z",
        "2026-07-12T10:11:12.Z",
    ];
    for text in rejected {
        for policy in &profiles {
            for result in [
                DataConverter::from(text).to_with::<UtcDateTime>(policy, ConversionLimits::default_ref()),
                DataConverter::from(text).into_target_with::<UtcDateTime>(policy, ConversionLimits::default_ref()),
            ] {
                assert!(
                    matches!(
                        result,
                        Err(ref error)
                            if error.kind() == DataConversionErrorKind::InvalidValue
                                && error.from_type() == Some(DataType::String)
                                && error.to_type() == DataType::Instant
                                && matches!(
                                    error.reason(),
                                    Some(InvalidValueReason::InvalidSyntax { .. })
                                )
                    ),
                    "unexpected result for {text}: {result:?}"
                );
            }
        }
    }
}

#[test]
#[cfg(feature = "time")]
fn test_instant_text_contract_and_entrypoints() {
    let profiles = [
        ConversionPolicy::default(),
        ConversionPolicy::lossy(),
        ConversionPolicy::env_friendly(),
    ];
    let valid = [
        "2026-11-30T04:00:00.123456789Z",
        "2026-11-30t04:00:00.123456789z",
        "2026-11-30 04:00:00.123456789+01:30",
        "2026-11-30T04:00:00-01:30",
        "2026-11-30T04:00:00+05:45",
        "2026-11-30T04:00:00-05:45",
        "2026-11-30 04:00:00Z",
        "2026-11-30T04:00:00.1Z",
        "2026-11-30T04:00:00.12Z",
        "2026-11-30T04:00:00.123Z",
        "2026-11-30T04:00:00.1234Z",
        "2026-11-30T04:00:00.12345Z",
        "2026-11-30T04:00:00.123456Z",
        "2026-11-30T04:00:00.1234567Z",
        "2026-11-30T04:00:00.12345678Z",
    ];
    for text in valid {
        for policy in &profiles {
            assert!(
                DataConverter::from(text)
                    .to_with::<UtcDateTime>(policy, ConversionLimits::default_ref())
                    .is_ok()
            );
        }
    }

    let invalid = [
        "2026-11-30x04:00:00.123456789Z",
        "2026-11-30.04:00:00.123456789Z",
        "2026-11-30T04:00:00.1234567899Z",
        "2026-11-30T04:00:00.1234567890Z",
        "2026-11-30T04:00:60Z",
        "2026-11-30T04:00:60.1+01:00",
        "2026-11-30T03:00:60-01:00",
        "2026-02-30T04:00:00Z",
        "2026-11-30T04:00:00+24:00",
        "2026-11-30T04:00:00+00:60",
        "2026-11-30T04:00:60Z",
    ];
    for text in invalid {
        for policy in &profiles {
            for result in [
                DataConverter::from(text).to_with::<UtcDateTime>(policy, ConversionLimits::default_ref()),
                DataConverter::from(text).into_target_with::<UtcDateTime>(policy, ConversionLimits::default_ref()),
            ] {
                assert!(
                    matches!(
                        result,
                        Err(ref error) if error.kind() == DataConversionErrorKind::InvalidValue
                            && error.to_type() == DataType::Instant
                            && matches!(error.reason(), Some(InvalidValueReason::InvalidSyntax { .. }))
                    ),
                    "unexpected result for {text}: {result:?}"
                );
            }
        }
    }

    let mut session = ConversionSession::new(&profiles[0], ConversionLimits::default_ref());
    let first = DataConverter::from("2026-11-30T04:00:00Z").to_in::<UtcDateTime>(&mut session);
    let bad = DataConverter::from("2026-11-30x04:00:00Z").to_in::<UtcDateTime>(&mut session);
    assert!(first.is_ok());
    assert!(bad.is_err());
    assert_eq!(session.items_used(), 2);
    assert_eq!(
        session.input_bytes_used(),
        ("2026-11-30T04:00:00Z".len() + "2026-11-30x04:00:00Z".len()) as u64,
    );

    let upper_overflow = "9999-12-31T23:59:59-01:00";
    let lower_overflow = "0000-01-01T00:00:00+01:00";
    let minute_overflow = ["9999-12-31T23:59:59-00:01", "0000-01-01T00:00:00+00:01"];
    let legal_reverse_offsets = ["9999-12-31T23:59:59+01:00", "0000-01-01T00:00:00-01:00"];
    for policy in &profiles {
        for text in legal_reverse_offsets {
            assert!(
                DataConverter::from(text)
                    .to_with::<UtcDateTime>(policy, ConversionLimits::default_ref())
                    .is_ok(),
                "legal reverse offset should remain in range: {text}",
            );
        }
    }
    for policy in &profiles {
        for text in [upper_overflow, lower_overflow, minute_overflow[0], minute_overflow[1]] {
            for result in [
                DataConverter::from(text).to_with::<UtcDateTime>(policy, ConversionLimits::default_ref()),
                DataConverter::from(text).into_target_with::<UtcDateTime>(policy, ConversionLimits::default_ref()),
            ] {
                assert!(
                    matches!(result, Err(ref error) if error.reason() == Some(&InvalidValueReason::OutOfRange)),
                    "{text}: {result:?}"
                );
            }
        }
    }
    for policy in &profiles {
        for text in [upper_overflow, lower_overflow, minute_overflow[0], minute_overflow[1]] {
            let mut session = ConversionSession::new(policy, ConversionLimits::default_ref());
            let error = DataConverter::from(text)
                .into_target_in::<UtcDateTime>(&mut session)
                .expect_err("UTC normalization outside the canonical years must fail");
            assert_eq!(error.reason(), Some(&InvalidValueReason::OutOfRange));
        }
    }
    let padded_upper_overflow = format!("{upper_overflow}\n");
    let error = DataConverter::from(padded_upper_overflow.as_str())
        .to_with::<UtcDateTime>(&ConversionPolicy::env_friendly(), ConversionLimits::default_ref())
        .expect_err("normalized UTC overflow must remain out of range");
    assert_eq!(error.reason(), Some(&InvalidValueReason::OutOfRange));
}

#[test]
#[cfg(feature = "time")]
fn test_instant_text_contract_for_batch_entrypoints() {
    let profiles = [
        ConversionPolicy::default(),
        ConversionPolicy::lossy(),
        ConversionPolicy::env_friendly(),
    ];
    let limits = ConversionLimits::default_ref();
    for text in ["9999-12-31T23:59:59-01:00", "0000-01-01T00:00:00+01:00"] {
        for policy in &profiles {
            let error = DataConverters::from_iterator([text].into_iter())
                .to_vec_with::<UtcDateTime>(policy, limits)
                .unwrap_err();
            assert_eq!(error.source_index(), 0);
            assert_eq!(error.conversion_error().reason(), Some(&InvalidValueReason::OutOfRange));
            let error = ScalarStringDataConverters::from(text)
                .to_vec_with::<UtcDateTime>(policy, limits)
                .unwrap_err();
            assert_eq!(error.source_index(), 0);
            assert_eq!(error.conversion_error().reason(), Some(&InvalidValueReason::OutOfRange));
        }
    }
}

#[test]
#[cfg(feature = "big-integer")]
fn test_data_converter_canonical_big_integer_text() {
    assert_eq!(
        DataConverter::from("+12345678901234567890")
            .to::<BigInt>()
            .expect("signed decimal BigInt should parse"),
        BigInt::from_str("12345678901234567890").expect("expected BigInt should parse"),
    );
}

#[test]
#[cfg(feature = "big-decimal")]
fn test_data_converter_canonical_big_decimal_text() {
    assert_eq!(
        DataConverter::from("1.25e3")
            .to::<BigDecimal>()
            .expect("exponent BigDecimal should parse"),
        BigDecimal::from(1_250),
    );
}

#[test]
#[cfg(feature = "url")]
fn test_data_converter_canonical_url_text() {
    assert_eq!(
        DataConverter::from("https://example.com/path")
            .to::<Url>()
            .expect("absolute URL should parse"),
        Url::parse("https://example.com/path").expect("expected URL should parse"),
    );
}

#[test]
#[cfg(feature = "json")]
fn test_data_converter_canonical_json_text() {
    assert_eq!(
        DataConverter::from("[1,true,null]")
            .to::<serde_json::Value>()
            .expect("any JSON value should parse"),
        serde_json::json!([1, true, null]),
    );
}

#[test]
#[cfg(feature = "json")]
fn test_data_converter_canonical_string_map_json_text() {
    assert_eq!(
        DataConverter::from(r#"{"key":"value"}"#)
            .to::<HashMap<String, String>>()
            .expect("string map JSON should parse")
            .get("key"),
        Some(&"value".to_string()),
    );
}

#[test]
fn test_data_converter_canonical_duration_text() {
    assert_eq!(
        DataConverter::from("1s")
            .to::<Duration>()
            .expect("duration with suffix should parse"),
        Duration::from_secs(1),
    );
}

/// Test parser-internal rejection branches for canonical temporal formats.
#[test]
#[cfg(feature = "time")]
fn test_data_converter_temporal_parsers_reject_invalid_components() {
    for value in ["2026-7-12", "2026-13-40"] {
        assert!(DataConverter::from(value).to::<Date>().is_err());
    }
    for value in ["1:02:03", "01:02:03.", "01:02:03.a", "25:00:00"] {
        assert!(DataConverter::from(value).to::<Time>().is_err());
    }
    for value in ["2026-13-40T01:02:03", "2026-07-12T25:00:00", "2026-07-12T01:02:03.a"] {
        assert!(DataConverter::from(value).to::<PrimitiveDateTime>().is_err());
    }
}

/// Verifies fixed-width temporal parsers reject non-canonical byte shapes.
#[test]
#[cfg(feature = "time")]
fn test_data_converter_temporal_parsers_reject_noncanonical_byte_shapes() {
    for value in ["2026- 7-12", "+001-01-01"] {
        assert_invalid_syntax(DataConverter::from(value).to::<Date>(), DataType::Date, "YYYY-MM-DD");
    }
    assert_invalid_syntax(
        DataConverter::from(" 1:02:03").to::<Time>(),
        DataType::Time,
        "HH:MM:SS[.fraction]",
    );
    assert_invalid_syntax(
        DataConverter::from("2026- 7-12T 1:02:03").to::<PrimitiveDateTime>(),
        DataType::DateTime,
        "YYYY-MM-DDTHH:MM:SS[.fraction]",
    );
}

/// Test that trim is applied exactly according to string options.
#[test]
fn test_data_converter_default_does_not_trim_any_text_parser() {
    assert!(matches!(
        DataConverter::from(" true ").to::<bool>(),
        Err(ref error) if error == &DataConversionError::invalid(
            DataType::String,
            DataType::Bool,
            InvalidValueReason::InvalidBoolean,
        ),
    ));
    assert_invalid_syntax(DataConverter::from(" 1 ").to::<i32>(), DataType::Int32, "integer");
    assert_invalid_syntax(
        DataConverter::from(" 1s ").to::<Duration>(),
        DataType::Duration,
        "[0-9]+(ns|us|µs|μs|ms|s|min|h|d)",
    );
}

/// Test char target conversion behavior.
#[test]
fn test_data_converter_char_target_conversions() {
    assert_eq!(
        DataConverter::from('z')
            .to::<char>()
            .expect("char should convert to char"),
        'z'
    );
    assert!(matches!(
        DataConverter::Unset(DataType::Char).to::<char>(),
        Err(ref error) if error == &DataConversionError::missing(DataType::Char, DataType::Char)
    ));
    assert_eq!(DataConverter::from("z").to::<char>(), Ok('z'));
    assert!(matches!(
        DataConverter::from(1i32).to::<char>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Unsupported
    ));
}

/// Test string target conversion from core scalar sources.
#[test]
fn test_data_converter_string_target_accepts_core_value_sources() {
    for (source, expected) in [
        (DataConverter::from("text"), "text"),
        (DataConverter::from(true), "true"),
        (DataConverter::from('A'), "A"),
        (DataConverter::from(1i8), "1"),
        (DataConverter::from(2i16), "2"),
        (DataConverter::from(3i32), "3"),
        (DataConverter::from(4i64), "4"),
        (DataConverter::from(5i128), "5"),
        (DataConverter::from(6u8), "6"),
        (DataConverter::from(7u16), "7"),
        (DataConverter::from(8u32), "8"),
        (DataConverter::from(9u64), "9"),
        (DataConverter::from(10u128), "10"),
        (DataConverter::from(Duration::from_millis(1)), "1ms"),
    ] {
        assert_eq!(
            source.to::<String>().expect("source should convert to string"),
            expected,
        );
    }
    assert_eq!(DataConverter::from(13.5_f32).to::<String>().unwrap(), "13.5");
    assert_eq!(DataConverter::from(14.5_f64).to::<String>().unwrap(), "14.5");
    assert_eq!(DataConverter::from(-0.0_f32).to::<String>().unwrap(), "-0");
    assert_eq!(DataConverter::from(-0.0_f64).to::<String>().unwrap(), "-0");
    assert_eq!(DataConverter::from(f64::NAN).to::<String>().unwrap(), "NaN");
    assert_eq!(DataConverter::from(f64::INFINITY).to::<String>().unwrap(), "inf");
    assert_eq!(DataConverter::from(f64::NEG_INFINITY).to::<String>().unwrap(), "-inf");
    assert!(matches!(
        DataConverter::Unset(DataType::String).to::<String>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Missing
    ));
}

#[test]
#[cfg(feature = "time")]
fn test_data_converter_string_target_accepts_time_sources() {
    let date = Date::from_calendar_date(2026, time::Month::May, 1).expect("test date should be valid");
    let time = Time::from_hms(12, 30, 45).expect("test time should be valid");
    let datetime = PrimitiveDateTime::new(date, time);
    let instant = datetime.assume_utc().to_utc();
    assert_eq!(DataConverter::from(date).to::<String>().unwrap(), "2026-05-01");
    assert_eq!(DataConverter::from(time).to::<String>().unwrap(), "12:30:45");
    assert_eq!(
        DataConverter::from(datetime).to::<String>().unwrap(),
        "2026-05-01T12:30:45",
    );
    assert_eq!(
        DataConverter::from(instant).to::<String>().unwrap(),
        "2026-05-01T12:30:45+00:00",
    );

    let fractional_time = Time::from_hms_nano(12, 30, 45, 123_456_789).expect("test time should be valid");
    let fractional_datetime = PrimitiveDateTime::new(date, fractional_time);
    let fractional_instant = fractional_datetime.assume_utc().to_utc();
    assert_eq!(
        DataConverter::from(fractional_time).to::<String>().unwrap(),
        "12:30:45.123456789",
    );
    assert_eq!(
        DataConverter::from(fractional_datetime).to::<String>().unwrap(),
        "2026-05-01T12:30:45.123456789",
    );
    assert_eq!(
        DataConverter::from(fractional_instant).to::<String>().unwrap(),
        "2026-05-01T12:30:45.123456789+00:00",
    );

    let millisecond_time = Time::from_hms_milli(12, 30, 45, 120).expect("test time should be valid");
    assert_eq!(
        DataConverter::from(millisecond_time).to::<String>().unwrap(),
        "12:30:45.12",
    );

    let trailing_zero_micros = Time::from_hms_micro(12, 30, 45, 123_400).expect("test time should be valid");
    let trailing_zero_datetime = PrimitiveDateTime::new(date, trailing_zero_micros);
    let trailing_zero_instant = trailing_zero_datetime.assume_utc().to_utc();
    assert_eq!(
        DataConverter::from(trailing_zero_micros).to::<String>().unwrap(),
        "12:30:45.1234"
    );
    assert_eq!(
        DataConverter::from(trailing_zero_datetime).to::<String>().unwrap(),
        "2026-05-01T12:30:45.1234",
    );
    assert_eq!(
        DataConverter::from(trailing_zero_instant).to::<String>().unwrap(),
        "2026-05-01T12:30:45.1234+00:00",
    );
    assert_eq!(DataConverter::from(fractional_time).to::<Time>(), Ok(fractional_time));
    assert_eq!(
        DataConverter::from(fractional_datetime).to::<PrimitiveDateTime>(),
        Ok(fractional_datetime)
    );
    assert_eq!(
        DataConverter::from(fractional_instant).to::<UtcDateTime>(),
        Ok(fractional_instant)
    );
}

#[test]
#[cfg(feature = "big-integer")]
fn test_data_converter_string_target_accepts_big_integer_source() {
    assert!(
        !DataConverter::from(BigInt::from(18))
            .to::<String>()
            .expect("BigInt should convert")
            .is_empty()
    );
}

#[test]
#[cfg(feature = "big-decimal")]
fn test_data_converter_string_target_accepts_big_decimal_source() {
    let value = BigDecimal::from_str("19.5").expect("test decimal should parse");
    assert!(
        !DataConverter::from(value)
            .to::<String>()
            .expect("BigDecimal should convert")
            .is_empty()
    );
}

#[test]
#[cfg(feature = "url")]
fn test_data_converter_string_target_accepts_url_source() {
    let value = Url::parse("https://example.com").expect("test URL should parse");
    assert!(
        !DataConverter::from(&value)
            .to::<String>()
            .expect("URL should convert")
            .is_empty()
    );
}

#[test]
#[cfg(feature = "json")]
fn test_data_converter_string_target_accepts_json_and_map_sources() {
    let map = HashMap::from([("k".to_owned(), "v".to_owned())]);
    let json = serde_json::json!({"k": "v"});
    assert!(
        !DataConverter::from(&map)
            .to::<String>()
            .expect("map should convert")
            .is_empty()
    );
    assert!(
        !DataConverter::from(&json)
            .to::<String>()
            .expect("JSON should convert")
            .is_empty()
    );
}

/// Test direct strict conversions for time target types.
#[test]
#[cfg(feature = "time")]
fn test_data_converter_strict_time_targets_cover_success_and_errors() {
    let date = Date::from_calendar_date(2026, time::Month::May, 1).expect("test date should be valid");
    let time = Time::from_hms(12, 30, 45).expect("test time should be valid");
    let datetime = PrimitiveDateTime::new(date, time);
    let instant = datetime.assume_utc().to_utc();

    assert_eq!(
        DataConverter::from(date)
            .to::<Date>()
            .expect("date conversion should succeed"),
        date
    );
    assert_eq!(
        DataConverter::from(time)
            .to::<Time>()
            .expect("time conversion should succeed"),
        time
    );
    assert_eq!(
        DataConverter::from(datetime)
            .to::<PrimitiveDateTime>()
            .expect("naive date-time conversion should succeed"),
        datetime
    );
    assert_eq!(
        DataConverter::from(instant)
            .to::<UtcDateTime>()
            .expect("UTC date-time conversion should succeed"),
        instant
    );
    assert!(matches!(
        DataConverter::Unset(DataType::Date).to::<Date>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Missing
    ));
    assert_eq!(DataConverter::from("2026-05-01").to::<Date>(), Ok(date));
    assert!(matches!(
        DataConverter::Unset(DataType::Time).to::<Time>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Missing
    ));
    assert!(matches!(
        DataConverter::from(1i32).to::<Time>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Unsupported
    ));
    assert!(matches!(
        DataConverter::Unset(DataType::DateTime).to::<PrimitiveDateTime>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Missing
    ));
    assert!(matches!(
        DataConverter::from(1i32).to::<PrimitiveDateTime>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Unsupported
    ));
    assert!(matches!(
        DataConverter::Unset(DataType::Instant).to::<UtcDateTime>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Missing
    ));
    assert!(matches!(
        DataConverter::from(1i32).to::<UtcDateTime>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Unsupported
    ));
}

#[test]
#[cfg(feature = "big-integer")]
fn test_data_converter_strict_big_integer_target() {
    let big_int = BigInt::from(18);
    assert_eq!(DataConverter::from(&big_int).to::<BigInt>(), Ok(big_int));
    assert!(matches!(
        DataConverter::Unset(DataType::BigInteger).to::<BigInt>(),
        Err(error) if error.kind() == DataConversionErrorKind::Missing
    ));
    assert_eq!(DataConverter::from(1i32).to::<BigInt>(), Ok(BigInt::from(1)));
}

#[test]
#[cfg(feature = "big-decimal")]
fn test_data_converter_strict_big_decimal_target() {
    let value = BigDecimal::from(19);
    assert_eq!(DataConverter::from(&value).to::<BigDecimal>(), Ok(value));
    assert!(matches!(
        DataConverter::Unset(DataType::BigDecimal).to::<BigDecimal>(),
        Err(error) if error.kind() == DataConversionErrorKind::Missing
    ));
    assert_eq!(DataConverter::from(1i32).to::<BigDecimal>(), Ok(BigDecimal::from(1)));
}

#[test]
fn test_data_converter_strict_string_map_target() {
    let map = HashMap::from([("k".to_owned(), "v".to_owned())]);
    assert_eq!(DataConverter::from(&map).to::<HashMap<String, String>>(), Ok(map));
    assert!(matches!(
        DataConverter::Unset(DataType::StringMap).to::<HashMap<String, String>>(),
        Err(error) if error.kind() == DataConversionErrorKind::Missing
    ));
    assert!(matches!(
        DataConverter::from(1i32).to::<HashMap<String, String>>(),
        Err(error) if error.kind() == DataConversionErrorKind::Unsupported
    ));
}

/// Test temporal conversions with strict target behavior.
#[test]
#[cfg(feature = "time")]
fn test_data_converter_temporal_and_complex_conversions() {
    let date = Date::from_calendar_date(2026, time::Month::May, 1).expect("test date should be valid");
    let time = Time::from_hms(12, 30, 45).expect("test time should be valid");
    let datetime = PrimitiveDateTime::new(date, time);
    let instant = datetime.assume_utc().to_utc();

    assert_eq!(
        DataConverter::from(date)
            .to::<Date>()
            .expect("date should convert strictly"),
        date
    );
    assert_eq!(
        DataConverter::from(time)
            .to::<Time>()
            .expect("time should convert strictly"),
        time
    );
    assert_eq!(
        DataConverter::from(datetime)
            .to::<PrimitiveDateTime>()
            .expect("datetime should convert strictly"),
        datetime
    );
    assert_eq!(
        DataConverter::from(instant)
            .to::<UtcDateTime>()
            .expect("instant should convert strictly"),
        instant
    );
    assert_eq!(
        DataConverter::from(date)
            .to::<String>()
            .expect("date should convert to string"),
        "2026-05-01"
    );
}

/// Verifies date formatting rejects years outside the canonical four digits.
#[test]
#[cfg(feature = "time")]
fn test_date_to_string_rejects_non_canonical_years() {
    let date = Date::from_calendar_date(-1, time::Month::January, 1).expect("test date should be valid in time");
    assert_non_canonical_year_rejected(DataConverter::from(date).to::<String>(), DataType::Date);
    if Date::MAX.year() > 9_999 {
        let date = Date::from_calendar_date(10_000, time::Month::January, 1).expect("large date should be valid");
        assert_eq!(DataConverter::from(date).to::<Date>(), Ok(date));
        assert_non_canonical_year_rejected(DataConverter::from(date).to::<String>(), DataType::Date);
    }
}

/// Verifies local date-time formatting rejects non-canonical years.
#[test]
#[cfg(feature = "time")]
fn test_datetime_to_string_rejects_non_canonical_years() {
    let time = Time::from_hms(0, 0, 0).expect("test time should be valid");
    let date = Date::from_calendar_date(-1, time::Month::January, 1).expect("test date should be valid in time");
    let datetime = PrimitiveDateTime::new(date, time);
    assert_non_canonical_year_rejected(DataConverter::from(datetime).to::<String>(), DataType::DateTime);
    if Date::MAX.year() > 9_999 {
        let date = Date::from_calendar_date(10_000, time::Month::January, 1).expect("large date should be valid");
        let datetime = PrimitiveDateTime::new(date, time);
        assert_eq!(DataConverter::from(datetime).to::<PrimitiveDateTime>(), Ok(datetime));
        assert_non_canonical_year_rejected(DataConverter::from(datetime).to::<String>(), DataType::DateTime);
    }
}

/// Verifies UTC instant formatting rejects non-canonical years.
#[test]
#[cfg(feature = "time")]
fn test_instant_to_string_rejects_non_canonical_years() {
    let time = Time::from_hms(0, 0, 0).expect("test time should be valid");
    let date = Date::from_calendar_date(-1, time::Month::January, 1).expect("test date should be valid in time");
    let datetime = PrimitiveDateTime::new(date, time);
    let instant = datetime.assume_utc().to_utc();
    assert_non_canonical_year_rejected(DataConverter::from(instant).to::<String>(), DataType::Instant);
    if Date::MAX.year() > 9_999 {
        let date = Date::from_calendar_date(10_000, time::Month::January, 1).expect("large date should be valid");
        let instant = PrimitiveDateTime::new(date, time).assume_utc().to_utc();
        assert_eq!(DataConverter::from(instant).to::<UtcDateTime>(), Ok(instant));
        assert_non_canonical_year_rejected(DataConverter::from(instant).to::<String>(), DataType::Instant);
    }
}

/// Verifies consuming String conversion reuses owned storage and still applies
/// normalization.
#[test]
fn test_data_converter_consuming_string_identity_reuses_owned_storage() {
    let source = String::from("owned payload");
    let source_pointer = source.as_ptr();
    let converted = DataConverter::from(source)
        .into_target::<String>()
        .expect("owned String identity conversion should succeed");

    assert_eq!(converted.as_ptr(), source_pointer);

    let borrowed = String::from("borrowed payload");
    let borrowed_pointer = borrowed.as_ptr();
    let converted = DataConverter::from(&borrowed)
        .into_target::<String>()
        .expect("borrowed String identity conversion should succeed");
    assert_ne!(converted.as_ptr(), borrowed_pointer);

    let options = ConversionPolicy::builder()
        .string_policy(StringConversionPolicy::builder().trim(true).build())
        .build();
    let trimmed = DataConverter::from(String::from("  payload  "))
        .into_target_with::<String>(&options, ConversionLimits::default_ref())
        .expect("consuming String conversion should still trim text");
    assert_eq!(trimmed, "payload");

    assert_eq!(DataConverter::from(7i32).into_target::<String>(), Ok("7".to_owned()),);
}

/// Verifies StringMap text conversion emits JSON members in canonical key
/// order.
#[test]
#[cfg(feature = "json")]
fn test_data_converter_string_map_to_string_orders_keys() {
    let source = HashMap::from([
        ("zeta".to_owned(), "last".to_owned()),
        ("alpha".to_owned(), "first".to_owned()),
        ("omega".to_owned(), "middle".to_owned()),
        ("beta".to_owned(), "second".to_owned()),
    ]);

    let converted = DataConverter::from(&source)
        .to::<String>()
        .expect("string map should convert to canonical JSON text");

    assert_eq!(
        converted,
        r#"{"alpha":"first","beta":"second","omega":"middle","zeta":"last"}"#,
    );
}

/// Verifies consuming URL-to-String conversion reuses the URL text storage.
#[test]
#[cfg(feature = "url")]
fn test_data_converter_consuming_url_to_string_reuses_storage() {
    let source = Url::parse("https://example.com/owned-payload").expect("test URL should parse");
    let source_pointer = source.as_str().as_ptr();

    let converted = DataConverter::from(source)
        .into_target::<String>()
        .expect("owned URL should convert to String");

    assert_eq!(converted, "https://example.com/owned-payload");
    assert_eq!(converted.as_ptr(), source_pointer);
}

/// Verifies consuming URL conversion reuses owned URL storage.
#[test]
#[cfg(feature = "url")]
fn test_data_converter_consuming_url_identity_reuses_owned_storage() {
    let source = Url::parse("https://example.com/owned-payload").expect("test URL should parse");
    let source_pointer = source.as_str().as_ptr();
    let converted = DataConverter::from(source)
        .into_target::<Url>()
        .expect("owned URL identity conversion should succeed");

    assert_eq!(converted.as_str().as_ptr(), source_pointer);

    let converted = DataConverter::from(String::from("https://example.com/non-identity-source"))
        .into_target::<Url>()
        .expect("owned URL text should convert through the borrowed path");
    assert_eq!(converted.as_str(), "https://example.com/non-identity-source",);
}
