// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Duration conversion tests.

use std::time::Duration;

#[cfg(feature = "big-integer")]
use num_bigint::BigInt;
use proptest::prop_assert_eq;
use proptest::prop_oneof;
use proptest::proptest;
use proptest::strategy::Just;
use proptest::strategy::Strategy;
use qubit_datatype::BlankStringPolicy;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionOperationLimits;
use qubit_datatype::ConversionPolicy;
use qubit_datatype::ConversionSession;
use qubit_datatype::ConversionResource;
use qubit_datatype::DataConverter;
use qubit_datatype::DataType;
use qubit_datatype::DurationConversionLimits;
use qubit_datatype::DurationConversionPolicy;
use qubit_datatype::DurationRoundingPolicy;
use qubit_datatype::DurationUnit;
use qubit_datatype::DurationUnitParseMode;
use qubit_datatype::InvalidValueReason;
use qubit_datatype::NumericConversionPolicy;
use qubit_datatype::SuffixlessDurationPolicy;
use qubit_datatype::converter::DataConversionErrorKind;
#[cfg(feature = "time")]
use time::Date;

/// Test Duration string formatting and parsing.
#[test]
fn test_data_converter_duration_string_conversion() {
    let duration = Duration::new(1, 500);
    let lossy = ConversionPolicy::lossy();
    let text: String = DataConverter::from(duration)
        .to_with(&lossy, ConversionLimits::default_ref())
        .expect("Duration should convert to string");
    assert_eq!(text, "1000ms");

    let direct: Duration = DataConverter::from(duration)
        .to()
        .expect("Duration should convert to Duration");
    assert_eq!(direct, duration);

    let parsed: Duration = DataConverter::from("1000000500ns")
        .to()
        .expect("duration string should parse");
    assert_eq!(parsed, duration);

    let millis: Duration = DataConverter::from("10ms")
        .to()
        .expect("duration string with milliseconds should parse");
    assert_eq!(millis, Duration::from_millis(10));

    let seconds: Duration = DataConverter::from("2s")
        .to()
        .expect("duration string with seconds should parse");
    assert_eq!(seconds, Duration::from_secs(2));

    let minutes: Duration = DataConverter::from("2min")
        .to()
        .expect("duration string with minutes should parse");
    assert_eq!(minutes, Duration::from_secs(120));

    let hours: Duration = DataConverter::from("2h")
        .to()
        .expect("duration string with hours should parse");
    assert_eq!(hours, Duration::from_secs(7200));

    let days: Duration = DataConverter::from("2d")
        .to()
        .expect("duration string with days should parse");
    assert_eq!(days, Duration::from_secs(172800));

    let micros: Duration = DataConverter::from("10µs")
        .to()
        .expect("canonical microsecond suffix should parse");
    assert_eq!(micros, Duration::from_micros(10));

    for source in ["10us", "10µs", "10μs"] {
        assert_eq!(
            DataConverter::from(source).to::<Duration>(),
            Ok(Duration::from_micros(10)),
        );
    }
    let non_canonical = DataConverter::from("10m")
        .to::<Duration>()
        .expect_err("strict mode should reject the minute alias");
    assert_eq!(
        non_canonical.reason(),
        Some(&InvalidValueReason::NonCanonicalDurationUnit { canonical: "min" }),
    );

    assert!(DataConverter::from("10").to::<Duration>().is_err());

    let env_friendly = ConversionPolicy::builder()
        .duration_policy(DurationConversionPolicy::env_friendly())
        .build();
    for source in ["10", "10us", "10μs", "10m"] {
        let parsed: Duration = DataConverter::from(source)
            .to_with(&env_friendly, ConversionLimits::default_ref())
            .expect("environment-friendly duration text should parse");
        let expected = if source == "10m" {
            Duration::from_secs(600)
        } else if source == "10" {
            Duration::from_millis(10)
        } else {
            Duration::from_micros(10)
        };
        assert_eq!(parsed, expected);
    }

    let options = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .suffixless_string_policy(SuffixlessDurationPolicy::Assume(DurationUnit::Seconds))
                .build(),
        )
        .build();
    let bare_seconds: Duration = DataConverter::from("10")
        .to_with(&options, ConversionLimits::default_ref())
        .expect("bare duration string should use configured seconds");
    assert_eq!(bare_seconds, Duration::from_secs(10));

    let reject_bare = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .suffixless_string_policy(SuffixlessDurationPolicy::Reject)
                .build(),
        )
        .build();
    let error = DataConverter::from("10")
        .to_with::<Duration>(&reject_bare, ConversionLimits::default_ref())
        .expect_err("suffixless input should be rejected");
    assert_eq!(
        error.reason(),
        Some(&InvalidValueReason::InvalidSyntax {
            expected: "[0-9]+(ns|us|µs|μs|ms|s|min|h|d)",
        }),
    );

    let no_suffix = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .output_unit(DurationUnit::Seconds)
                .append_unit_suffix(false)
                .rounding_policy(DurationRoundingPolicy::HalfUp)
                .build(),
        )
        .build();
    let text: String = DataConverter::from(Duration::from_millis(1500))
        .to_with(&no_suffix, ConversionLimits::default_ref())
        .expect("Duration should convert to suffixless rounded seconds");
    assert_eq!(text, "2");

    assert!(matches!(
        DataConverter::from("badns").to::<Duration>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::InvalidValue
    ));
    let blank_policy = ConversionPolicy::builder()
        .blank_string_policy(BlankStringPolicy::Reject)
        .build();
    let blank = DataConverter::from("")
        .to_with::<Duration>(&blank_policy, ConversionLimits::default_ref())
        .expect_err("blank duration should be rejected");
    assert_eq!(blank.kind(), DataConversionErrorKind::InvalidValue);
    assert_eq!(blank.reason(), Some(&InvalidValueReason::BlankRejected));
    assert_eq!(blank.from_type(), Some(DataType::String));
    assert_eq!(blank.to_type(), DataType::Duration);
    let unsupported_unit = DataConverter::from("10fortnights")
        .to::<Duration>()
        .expect_err("unknown duration unit should be rejected");
    assert_eq!(
        unsupported_unit.reason(),
        Some(&InvalidValueReason::UnsupportedDurationUnit),
    );
    assert_eq!(unsupported_unit.from_type(), Some(DataType::String));
    assert_eq!(unsupported_unit.to_type(), DataType::Duration);
    assert!(!unsupported_unit.to_string().contains("10fortnights"));
    let overflowing_duration = format!("{}ns", (u64::MAX as u128 + 1) * 1_000_000_000);
    assert!(matches!(
        DataConverter::from(overflowing_duration).to::<Duration>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::InvalidValue
    ));
    let overflowing_days = format!("{}d", u64::MAX / (24 * 60 * 60) + 1);
    assert!(matches!(
        DataConverter::from(overflowing_days).to::<Duration>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::InvalidValue
    ));
    assert!(matches!(
        DataConverter::Unset(DataType::Duration).to::<Duration>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Missing
    ));
    assert!(matches!(
        DataConverter::from(1i32).to::<Duration>(),
        Ok(duration) if duration == Duration::from_millis(1)
    ));
}

/// Invalid duration guidance follows the configured suffix and unit policies.
#[test]
fn test_duration_syntax_guidance_uses_policy() {
    let cases = [
        (
            SuffixlessDurationPolicy::Reject,
            DurationUnitParseMode::Strict,
            "[0-9]+(ns|us|µs|μs|ms|s|min|h|d)",
        ),
        (
            SuffixlessDurationPolicy::Reject,
            DurationUnitParseMode::Lenient,
            "[0-9]+(ns|us|µs|μs|ms|s|min|m|h|d)",
        ),
        (
            SuffixlessDurationPolicy::Assume(DurationUnit::Seconds),
            DurationUnitParseMode::Strict,
            "[0-9]+(ns|us|µs|μs|ms|s|min|h|d)?",
        ),
        (
            SuffixlessDurationPolicy::Assume(DurationUnit::Seconds),
            DurationUnitParseMode::Lenient,
            "[0-9]+(ns|us|µs|μs|ms|s|min|m|h|d)?",
        ),
    ];

    for (suffixless_policy, unit_parse_mode, expected) in cases {
        let policy = ConversionPolicy::builder()
            .duration_policy(
                DurationConversionPolicy::builder()
                    .suffixless_string_policy(suffixless_policy)
                    .unit_parse_mode(unit_parse_mode)
                    .build(),
            )
            .build();
        let error = DataConverter::from("badns")
            .to_with::<Duration>(&policy, ConversionLimits::default_ref())
            .expect_err("malformed duration should report syntax guidance");
        assert_eq!(error.reason(), Some(&InvalidValueReason::InvalidSyntax { expected }),);
        assert_eq!(error.from_type(), Some(DataType::String));
        assert_eq!(error.to_type(), DataType::Duration);
        assert!(!error.to_string().contains("badns"));
    }
}

/// Test that converter-level duration parsing exposes its resource limit.
#[test]
fn test_data_converter_duration_enforces_text_limit() {
    let options = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .duration_limits(DurationConversionLimits::builder().max_text_bytes(3).build())
        .build();

    assert_eq!(
        DataConverter::from("2ms").to_with::<Duration>(&options, &limits),
        Ok(Duration::from_millis(2)),
    );
    let error = DataConverter::from("20ms")
        .to_with::<Duration>(&options, &limits)
        .expect_err("oversized duration text should be rejected");
    assert_eq!(error.kind(), DataConversionErrorKind::LimitExceeded);
    assert_eq!(error.resource(), Some(ConversionResource::DurationTextBytes));
    assert_eq!(error.configured_limit(), Some(3));
    assert_eq!(error.observed_lower_bound(), Some(4));
}

/// Test that numeric input, suffixless strings, and output use independent
/// Duration units.
#[test]
fn test_data_converter_duration_uses_independent_unit_policies() {
    let options = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .numeric_input_unit(DurationUnit::Seconds)
                .suffixless_string_policy(SuffixlessDurationPolicy::Assume(DurationUnit::Minutes))
                .output_unit(DurationUnit::Hours)
                .build(),
        )
        .build();

    assert_eq!(
        DataConverter::from(2u64).to_with::<Duration>(&options, ConversionLimits::default_ref()),
        Ok(Duration::from_secs(2)),
    );
    assert_eq!(
        DataConverter::from("2").to_with::<Duration>(&options, ConversionLimits::default_ref()),
        Ok(Duration::from_secs(120)),
    );
    assert_eq!(
        DataConverter::from(Duration::from_secs(7_200)).to_with::<String>(&options, ConversionLimits::default_ref()),
        Ok("2h".to_string()),
    );
}

/// Test Duration conversions with integer sources and targets.
#[test]
fn test_data_converter_duration_integer_conversion_uses_configured_unit() {
    let duration: Duration = DataConverter::from(1500u64)
        .to()
        .expect("integer duration should use default milliseconds");
    assert_eq!(duration, Duration::from_millis(1500));

    let options = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .numeric_input_unit(DurationUnit::Seconds)
                .output_unit(DurationUnit::Seconds)
                .build(),
        )
        .build();
    let duration: Duration = DataConverter::from(2u64)
        .to_with(&options, ConversionLimits::default_ref())
        .expect("integer duration should use configured seconds");
    assert_eq!(duration, Duration::from_secs(2));

    let integer_sources = [
        DataConverter::from(1i8),
        DataConverter::from(1i16),
        DataConverter::from(1i64),
        DataConverter::from(1i128),
        DataConverter::from(1u8),
        DataConverter::from(1u16),
        DataConverter::from(1u32),
        DataConverter::from(1u128),
    ];
    for source in integer_sources {
        let duration: Duration = source
            .to_with(&options, ConversionLimits::default_ref())
            .expect("integer source should convert with configured seconds");
        assert_eq!(duration, Duration::from_secs(1));
    }

    let lossy_options = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .numeric_input_unit(DurationUnit::Seconds)
                .output_unit(DurationUnit::Seconds)
                .rounding_policy(DurationRoundingPolicy::HalfUp)
                .build(),
        )
        .build();
    let units: u64 = DataConverter::from(Duration::from_millis(1499))
        .to_with(&lossy_options, ConversionLimits::default_ref())
        .expect("Duration should round to configured integer unit");
    assert_eq!(units, 1);

    let units: u64 = DataConverter::from(Duration::from_millis(1500))
        .to_with(&lossy_options, ConversionLimits::default_ref())
        .expect("Duration should round half up to configured integer unit");
    assert_eq!(units, 2);

    let signed_units: i64 = DataConverter::from(Duration::from_millis(1500))
        .to_with(&lossy_options, ConversionLimits::default_ref())
        .expect("Duration should convert to signed integer units");
    assert_eq!(signed_units, 2);

    assert!(matches!(
        DataConverter::from(-1i32).to::<Duration>(),
        Err(conversion_error) if matches!(conversion_error.reason(), Some(InvalidValueReason::NegativeDuration)
    )));
    assert!(DataConverter::from(u128::from(u64::MAX) + 1).to::<Duration>().is_ok());

    let overflowing_options = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .numeric_input_unit(DurationUnit::Days)
                .build(),
        )
        .build();
    assert!(matches!(
        DataConverter::from(u64::MAX).to_with::<Duration>(&overflowing_options, ConversionLimits::default_ref()),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::InvalidValue
    ));
    assert!(matches!(
        DataConverter::from(i128::from(u64::MAX))
            .to_with::<Duration>(&overflowing_options, ConversionLimits::default_ref()),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::InvalidValue
    ));
}

/// Tests arbitrary-precision integer Duration conversion policies.
#[cfg(feature = "big-integer")]
#[test]
fn test_data_converter_duration_big_integer_conversion_uses_configured_unit() {
    let options = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .numeric_input_unit(DurationUnit::Seconds)
                .build(),
        )
        .build();
    let big_integer = BigInt::from(3u8);
    assert_eq!(
        DataConverter::from(&big_integer).to_with::<Duration>(&options, ConversionLimits::default_ref()),
        Ok(Duration::from_secs(3)),
    );
    for value in [BigInt::from(-1), -(BigInt::from(u128::MAX) + 1u8)] {
        assert!(matches!(
            DataConverter::from(&value).to::<Duration>(),
            Err(error) if matches!(error.reason(), Some(InvalidValueReason::NegativeDuration)),
        ));
    }
    let overflowing_options = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .numeric_input_unit(DurationUnit::Days)
                .build(),
        )
        .build();
    assert!(
        DataConverter::from(&BigInt::from(u64::MAX))
            .to_with::<Duration>(&overflowing_options, ConversionLimits::default_ref())
            .is_err(),
    );
}

/// Tests time values remain unsupported Duration sources.
#[cfg(feature = "time")]
#[test]
fn test_data_converter_duration_rejects_time_source() {
    assert!(matches!(
        DataConverter::from(
            Date::from_calendar_date(2026, time::Month::May, 1).expect("test date")
        )
        .to::<Duration>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Unsupported
    ));
}

/// Test canonical duration text conversion.
#[test]
fn test_data_converter_duration_text() {
    assert_eq!(DataConverter::from("2s").to::<Duration>(), Ok(Duration::from_secs(2)));
}

/// Test duration formatting and integer conversion honor Duration rounding.
#[test]
fn test_data_converter_duration_targets_honor_rounding_policy() {
    let exact = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .output_unit(DurationUnit::Seconds)
                .build(),
        )
        .build();
    let duration = Duration::from_millis(1_500);
    assert!(matches!(
        DataConverter::from(duration).to_with::<String>(&exact, ConversionLimits::default_ref()),
        Err(conversion_error) if matches!(conversion_error.reason(), Some(InvalidValueReason::PrecisionLoss)),
    ));
    assert!(matches!(
        DataConverter::from(duration).to_with::<u64>(&exact, ConversionLimits::default_ref()),
        Err(conversion_error) if matches!(conversion_error.reason(), Some(InvalidValueReason::PrecisionLoss)),
    ));

    let lossy = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .output_unit(DurationUnit::Seconds)
                .rounding_policy(DurationRoundingPolicy::HalfUp)
                .build(),
        )
        .build();
    assert_eq!(
        DataConverter::from(duration).to_with::<String>(&lossy, ConversionLimits::default_ref()),
        Ok("2s".to_string()),
    );
    assert_eq!(
        DataConverter::from(duration).to_with::<u64>(&lossy, ConversionLimits::default_ref()),
        Ok(2)
    );
}

/// Test Duration rounding remains independent of all numeric policies.
#[test]
fn test_data_converter_duration_rounding_is_independent() {
    let duration = Duration::from_millis(1_500);
    let numeric_lossy = ConversionPolicy::builder()
        .numeric_policy(NumericConversionPolicy::lossy())
        .duration_policy(
            DurationConversionPolicy::builder()
                .output_unit(DurationUnit::Seconds)
                .build(),
        )
        .build();
    assert!(
        DataConverter::from(duration)
            .to_with::<u64>(&numeric_lossy, ConversionLimits::default_ref())
            .is_err()
    );

    let duration_lossy = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .output_unit(DurationUnit::Seconds)
                .rounding_policy(DurationRoundingPolicy::HalfUp)
                .build(),
        )
        .build();
    assert_eq!(
        DataConverter::from(duration).to_with::<u64>(&duration_lossy, ConversionLimits::default_ref()),
        Ok(2),
    );
    assert!(
        DataConverter::from("3.9")
            .to_with::<i32>(&duration_lossy, ConversionLimits::default_ref())
            .is_err()
    );
}

/// Test Duration text honors the configured explicit unit parse mode.
#[test]
fn test_data_converter_duration_text_honors_unit_parse_mode() {
    let strict = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .unit_parse_mode(DurationUnitParseMode::Strict)
                .build(),
        )
        .build();
    for source in ["2us", "2µs", "2μs"] {
        assert_eq!(
            DataConverter::from(source).to_with::<Duration>(&strict, ConversionLimits::default_ref()),
            Ok(Duration::from_micros(2)),
        );
    }
    let non_canonical = DataConverter::from("2m")
        .to_with::<Duration>(&strict, ConversionLimits::default_ref())
        .expect_err("strict mode should reject the minute alias");
    assert_eq!(
        non_canonical.reason(),
        Some(&InvalidValueReason::NonCanonicalDurationUnit { canonical: "min" }),
    );

    let reject_suffixless_strict = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .suffixless_string_policy(SuffixlessDurationPolicy::Reject)
                .unit_parse_mode(DurationUnitParseMode::Strict)
                .build(),
        )
        .build();
    let error = DataConverter::from("2")
        .to_with::<Duration>(&reject_suffixless_strict, ConversionLimits::default_ref())
        .expect_err("suffixless strict input should be rejected");
    assert_eq!(
        error.reason(),
        Some(&InvalidValueReason::InvalidSyntax {
            expected: "[0-9]+(ns|us|µs|μs|ms|s|min|h|d)",
        }),
    );
}

/// Test large unit counts that still fit in `Duration` after decomposition.
#[test]
fn test_data_converter_duration_accepts_large_representable_unit_counts() {
    let count = u128::from(u64::MAX) + 1;
    for (unit, suffix, expected) in [
        (
            DurationUnit::Nanoseconds,
            "ns",
            Duration::new(u64::MAX / 1_000_000_000, 709_551_616),
        ),
        (
            DurationUnit::Microseconds,
            "µs",
            Duration::new(u64::MAX / 1_000_000, 551_616_000),
        ),
        (
            DurationUnit::Milliseconds,
            "ms",
            Duration::new(u64::MAX / 1_000, 616_000_000),
        ),
    ] {
        let options = ConversionPolicy::builder()
            .duration_policy(DurationConversionPolicy::builder().numeric_input_unit(unit).build())
            .build();
        assert_eq!(
            DataConverter::from(count).to_with::<Duration>(&options, ConversionLimits::default_ref()),
            Ok(expected),
        );
        assert_eq!(
            DataConverter::from(format!("{count}{suffix}")).to::<Duration>(),
            Ok(expected),
        );
    }
}

/// Test every duration overflow boundary is classified as out of range.
#[test]
fn test_data_converter_duration_rejects_unrepresentable_counts() {
    let seconds = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .numeric_input_unit(DurationUnit::Seconds)
                .suffixless_string_policy(SuffixlessDurationPolicy::Assume(DurationUnit::Seconds))
                .build(),
        )
        .build();
    for result in [
        DataConverter::from(u128::MAX).to_with::<Duration>(&seconds, ConversionLimits::default_ref()),
        DataConverter::from(format!("{}s", u128::MAX)).to_with::<Duration>(&seconds, ConversionLimits::default_ref()),
        DataConverter::from(format!("{}0s", u128::MAX)).to_with::<Duration>(&seconds, ConversionLimits::default_ref()),
    ] {
        assert!(matches!(
            result,
            Err(conversion_error) if matches!(conversion_error.reason(), Some(InvalidValueReason::OutOfRange)),
        ));
    }
}

/// Duration text output rejects rounded unit counts that cannot be parsed
/// back into `Duration`.
#[test]
fn test_data_converter_duration_max_text_rounding_is_representable() {
    let cases = [
        (DurationUnit::Nanoseconds, true),
        (DurationUnit::Microseconds, false),
        (DurationUnit::Milliseconds, false),
        (DurationUnit::Seconds, false),
    ];

    for (unit, representable) in cases {
        let policy = ConversionPolicy::builder()
            .duration_policy(
                DurationConversionPolicy::builder()
                    .output_unit(unit)
                    .rounding_policy(DurationRoundingPolicy::HalfUp)
                    .build(),
            )
            .build();
        let borrowed = DataConverter::from(Duration::MAX)
            .to_with::<String>(&policy, ConversionLimits::default_ref());
        if representable {
            let text = borrowed.expect("nanosecond maximum should remain representable");
            let parsed = DataConverter::from(text.as_str())
                .to_with::<Duration>(&policy, ConversionLimits::default_ref())
                .expect("formatted maximum should parse");
            assert_eq!(parsed, Duration::MAX);
        } else {
            let error = borrowed.expect_err("rounded unit count must not exceed Duration::MAX");
            assert_eq!(error.reason(), Some(&InvalidValueReason::OutOfRange));
            assert_eq!(error.from_type(), Some(DataType::Duration));
            assert_eq!(error.to_type(), DataType::String);
            let consumed = DataConverter::from(Duration::MAX)
                .into_target_with::<String>(&policy, ConversionLimits::default_ref())
                .expect_err("consuming output must reject the same overflow");
            assert_eq!(consumed.reason(), Some(&InvalidValueReason::OutOfRange));
        }
    }

    // Before the range check, lossy milliseconds formatted this duration as
    // `18446744073709551616000ms`, which the duration parser cannot represent.
    let lossy = ConversionPolicy::lossy();
    let legacy_ms = DataConverter::from(Duration::MAX)
        .to_with::<String>(&lossy, ConversionLimits::default_ref())
        .expect_err("legacy rounded milliseconds exceed Duration::MAX");
    assert_eq!(legacy_ms.reason(), Some(&InvalidValueReason::OutOfRange));
    assert_eq!(
        DataConverter::from("18446744073709551616000ms")
            .to::<Duration>()
            .expect_err("legacy millisecond text cannot be read back")
            .reason(),
        Some(&InvalidValueReason::OutOfRange),
    );

    let exact_policy = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .output_unit(DurationUnit::Seconds)
                .rounding_policy(DurationRoundingPolicy::Reject)
                .build(),
        )
        .build();
    let exact = Duration::from_secs(7);
    let text = DataConverter::from(exact)
        .to_with::<String>(&exact_policy, ConversionLimits::default_ref())
        .expect("exact duration should format through a borrowed source");
    assert_eq!(
        DataConverter::from(text.as_str()).to::<Duration>(),
        Ok(exact),
    );
    let consumed_text = DataConverter::from(exact)
        .into_target_with::<String>(&exact_policy, ConversionLimits::default_ref())
        .expect("consumed output should format successfully");
    assert_eq!(
        DataConverter::from(consumed_text).into_target::<Duration>(),
        Ok(exact),
    );

    let no_output = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_output_bytes(0).build())
        .build();
    let overflow_before_budget = DataConverter::from(Duration::MAX)
        .to_with::<String>(&lossy, &no_output)
        .expect_err("range error should precede output-budget writes");
    assert_eq!(
        overflow_before_budget.reason(),
        Some(&InvalidValueReason::OutOfRange),
    );
    let mut session = ConversionSession::new(&lossy, &no_output);
    let _ = DataConverter::from(Duration::MAX)
        .to_in::<String>(&mut session)
        .expect_err("range failure must leave the output budget untouched");
    assert_eq!(session.output_bytes_used(), 0);
}

/// Tests arbitrary-precision counts beyond `u128` are out of range.
#[cfg(feature = "big-integer")]
#[test]
fn test_data_converter_duration_rejects_unrepresentable_big_integer_counts() {
    let seconds = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .numeric_input_unit(DurationUnit::Seconds)
                .build(),
        )
        .build();
    let above_u128 = BigInt::from(u128::MAX) + BigInt::from(1u8);
    assert!(matches!(
        DataConverter::from(&above_u128).to_with::<Duration>(&seconds, ConversionLimits::default_ref()),
        Err(error) if matches!(error.reason(), Some(InvalidValueReason::OutOfRange)),
    ));
}

/// Creates arbitrary supported Duration units for property tests.
fn duration_unit_strategy() -> impl Strategy<Value = DurationUnit> {
    prop_oneof![
        Just(DurationUnit::Nanoseconds),
        Just(DurationUnit::Microseconds),
        Just(DurationUnit::Milliseconds),
        Just(DurationUnit::Seconds),
        Just(DurationUnit::Minutes),
        Just(DurationUnit::Hours),
        Just(DurationUnit::Days),
    ]
}

proptest! {
    /// Test that exact integer Duration values survive formatting and parsing.
    #[test]
    fn test_data_converter_duration_exact_round_trip_property(
        unit in duration_unit_strategy(),
        value in 0u64..=1_000_000,
    ) {
        let options = ConversionPolicy::builder().duration_policy(
            DurationConversionPolicy::builder()
                .numeric_input_unit(unit)
                .suffixless_string_policy(
                    SuffixlessDurationPolicy::Assume(unit),
                )
                .output_unit(unit).build(),
        ).build();
        let duration = DataConverter::from(value)
            .to_with::<Duration>(&options, ConversionLimits::default_ref())
            .expect("bounded unit count should fit Duration");
        let text = DataConverter::from(duration)
            .to_with::<String>(&options, ConversionLimits::default_ref())
            .expect("exactly represented Duration should format");
        let restored = DataConverter::from(text)
            .to_with::<Duration>(&options, ConversionLimits::default_ref())
            .expect("formatted Duration should parse");

        prop_assert_eq!(restored, duration);
    }

    /// Test that arbitrary UTF-8 strings never panic in Duration parsing.
    #[test]
    fn test_data_converter_duration_arbitrary_string_never_panics(value in ".*") {
        let _ = DataConverter::from(value).to::<Duration>();
    }
}
