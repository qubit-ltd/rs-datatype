// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Allocation regressions for conversion rejection before materialization.

use std::alloc::GlobalAlloc;
use std::alloc::Layout;
use std::alloc::System;
use std::cell::Cell;

#[cfg(feature = "big-decimal")]
use bigdecimal::BigDecimal;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
use num_bigint::BigInt;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionOperationLimits;
use qubit_datatype::ConversionPolicy;
use qubit_datatype::ConversionResource;
use qubit_datatype::ConversionSession;
#[cfg(feature = "big-decimal")]
use qubit_datatype::DataConversionErrorKind;
#[cfg(feature = "big-decimal")]
use qubit_datatype::DataConversionTarget;
use qubit_datatype::DataConverter;
use qubit_datatype::DataConverters;
#[cfg(feature = "big-decimal")]
use qubit_datatype::DataType;
#[cfg(feature = "big-decimal")]
use qubit_datatype::InvalidValueReason;
#[cfg(feature = "big-integer")]
use qubit_datatype::NumericConversionLimits;
use qubit_datatype::converter::CollectionConversionLimits;
use qubit_datatype::converter::CollectionConversionPolicy;
#[cfg(feature = "time")]
use time::UtcDateTime;
#[cfg(feature = "url")]
use url::Url;

/// Delegates allocation to the system while measuring only the current test
/// thread.
struct TrackingAllocator;

thread_local! {
    static MAX_ALLOCATION: Cell<Option<usize>> = const { Cell::new(None) };
    static ALLOCATION_COUNT: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Records a requested allocation size without allocating or panicking during
/// TLS teardown.
fn record_allocation(size: usize) {
    let _ = MAX_ALLOCATION.try_with(|maximum| {
        if let Some(previous) = maximum.get() {
            maximum.set(Some(previous.max(size)));
        }
    });
    let _ = ALLOCATION_COUNT.try_with(|count| {
        if let Some(previous) = count.get() {
            count.set(Some(previous + 1));
        }
    });
}

// SAFETY: Every operation forwards its original pointer and layout unchanged to
// System. The thread-local counter owns no allocation and never unwinds.
unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: The caller provides a valid allocation layout, forwarded
        // unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: The caller provides a valid allocation layout, forwarded
        // unchanged.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record_allocation(size);
        // SAFETY: The pointer originates from System and the caller supplies
        // its original layout and a valid new size, all forwarded
        // unchanged.
        unsafe { System.realloc(pointer, layout, size) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: The pointer originates from System and the caller supplies
        // the matching layout; this wrapper preserves both values.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

/// Confirms large-scale fractional BigDecimals fail without formatting their
/// large coefficients, across ownership and consumption modes.
#[cfg(feature = "big-decimal")]
fn assert_large_scale_fraction_rejection<T: DataConversionTarget>() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::default();
    for scale in [20_u32, 37] {
        for negative in [false, true] {
            let magnitude = (BigInt::from(1_u8) << 1_000_000_usize)
                * BigInt::from(10_u8).pow(scale)
                + BigInt::from(1_u8);
            let coefficient = if negative { -magnitude } else { magnitude };
            let decimal = BigDecimal::new(coefficient, i64::from(scale));
            for owned in [false, true] {
                for consume in [false, true] {
                    let source = if owned {
                        DataConverter::from(decimal.clone())
                    } else {
                        DataConverter::from(&decimal)
                    };
                    let mut session = ConversionSession::new(&policy, &limits);
                    let (result, maximum) = measure(|| {
                        if consume {
                            source.into_target_in::<T>(&mut session)
                        } else {
                            source.to_in::<T>(&mut session)
                        }
                    });
                    let error = result.err().expect("the fractional input must fail");
                    assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
                    assert_eq!(error.reason(), Some(&InvalidValueReason::PrecisionLoss));
                    assert_eq!(error.from_type(), Some(DataType::BigDecimal));
                    assert_eq!(error.to_type(), T::DATA_TYPE);
                    assert_eq!(session.items_used(), 1);
                    assert_eq!(session.output_bytes_used(), 0);
                    assert!(maximum < 4096, "rejection allocated {maximum} bytes");
                }
            }
        }
    }
}

/// Strict large-scale fractional rejection must avoid coefficient formatting.
#[cfg(feature = "big-decimal")]
#[test]
fn test_large_scale_fraction_rejection_avoids_formatting() {
    assert_large_scale_fraction_rejection::<i32>();
    #[cfg(feature = "big-integer")]
    assert_large_scale_fraction_rejection::<BigInt>();
}

/// Batch rejection must not allocate target slots for unvisited items.
#[test]
fn test_batch_rejection_does_not_preallocate_target_slots() {
    const COUNT: usize = 65_536;
    let policy = ConversionPolicy::strict();
    for (input_maximum, output_maximum, resource, expected_input) in [
        (0, 64 * 1024 * 1024, ConversionResource::InputBytes, 0),
        (64 * 1024 * 1024, 0, ConversionResource::OutputBytes, 1),
    ] {
        let limits = ConversionLimits::builder()
            .operation_limits(
                ConversionOperationLimits::builder()
                    .max_items(COUNT as u64)
                    .max_input_bytes(input_maximum)
                    .max_output_bytes(output_maximum)
                    .build(),
            )
            .build();
        for adapter in 0..4 {
            let values = vec![String::from("1"); COUNT];
            let mut session = ConversionSession::new(&policy, &limits);
            let (result, maximum) = measure(|| match adapter {
                0 => DataConverters::from(values.as_slice()).to_vec_in::<String>(&mut session),
                1 => DataConverters::from(&values).to_vec_in::<String>(&mut session),
                2 => DataConverters::from(values).to_vec_in::<String>(&mut session),
                _ => DataConverters::from_iterator(values.iter()).to_vec_in::<String>(&mut session),
            });
            let error = result.expect_err("the first item must exceed its budget");
            assert_eq!(error.source_index(), 0);
            assert_eq!(error.conversion_error().resource(), Some(resource));
            assert_eq!(session.items_used(), 1);
            assert_eq!(session.input_bytes_used(), expected_input);
            assert_eq!(session.output_bytes_used(), 0);
            assert!(
                maximum < 4096,
                "adapter {adapter} allocated {maximum} bytes"
            );
        }
    }
}

/// Stops measurement even when the measured operation unwinds.
struct MeasurementGuard;

impl Drop for MeasurementGuard {
    fn drop(&mut self) {
        MAX_ALLOCATION.with(|maximum| maximum.set(None));
        ALLOCATION_COUNT.with(|count| count.set(None));
    }
}

/// Runs one operation and returns its result and largest allocation request.
/// Input setup and result assertions must occur outside this non-nested scope.
fn measure<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    MAX_ALLOCATION.with(|maximum| maximum.set(Some(0)));
    ALLOCATION_COUNT.with(|count| count.set(Some(0)));
    let guard = MeasurementGuard;
    let result = operation();
    let maximum = MAX_ALLOCATION.with(|maximum| maximum.get().unwrap_or(0));
    drop(guard);
    (result, maximum)
}

/// Measures allocation requests with the existing thread-local guard.
fn measure_with_count<T>(operation: impl FnOnce() -> T) -> (T, usize, usize) {
    MAX_ALLOCATION.with(|maximum| maximum.set(Some(0)));
    ALLOCATION_COUNT.with(|count| count.set(Some(0)));
    let guard = MeasurementGuard;
    let result = operation();
    let maximum = MAX_ALLOCATION.with(|maximum| maximum.get().unwrap_or(0));
    let count = ALLOCATION_COUNT.with(|count| count.get().unwrap_or(0));
    drop(guard);
    (result, maximum, count)
}

/// Creates a small output budget before measuring conversion allocations.
fn output_limits() -> ConversionLimits {
    ConversionLimits::builder()
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_output_bytes(8)
                .build(),
        )
        .build()
}

/// Temporal output checks budget the complete canonical text before allocating.
#[cfg(feature = "time")]
#[test]
fn test_temporal_string_output_allocation_and_budget() {
    use qubit_datatype::DataConversionErrorKind;
    use time::Month;

    let date = time::Date::from_calendar_date(2026, Month::December, 3).expect("valid test date");
    let fractional_time =
        time::Time::from_hms_nano(10, 15, 30, 123_456_789).expect("valid test time");
    let whole_time = time::Time::from_hms(10, 15, 30).expect("valid test time");
    let trailing_zero_time =
        time::Time::from_hms_nano(10, 15, 30, 123_400_000).expect("valid test time");
    let cases = [
        (DataConverter::from(date), "2026-12-03"),
        (DataConverter::from(fractional_time), "10:15:30.123456789"),
        (DataConverter::from(whole_time), "10:15:30"),
        (DataConverter::from(trailing_zero_time), "10:15:30.1234"),
        (
            DataConverter::from(time::PrimitiveDateTime::new(date, fractional_time)),
            "2026-12-03T10:15:30.123456789",
        ),
        (
            DataConverter::from(time::PrimitiveDateTime::new(date, whole_time)),
            "2026-12-03T10:15:30",
        ),
        (
            DataConverter::from(
                time::PrimitiveDateTime::new(date, fractional_time)
                    .assume_utc()
                    .to_utc(),
            ),
            "2026-12-03T10:15:30.123456789+00:00",
        ),
        (
            DataConverter::from(
                time::PrimitiveDateTime::new(date, whole_time)
                    .assume_utc()
                    .to_utc(),
            ),
            "2026-12-03T10:15:30+00:00",
        ),
    ];
    let policy = ConversionPolicy::strict();

    for (source, expected) in cases {
        // Warm conversion machinery before enabling allocation tracking.
        assert_eq!(
            source.to::<String>().expect("valid temporal format"),
            expected
        );
        for consume in [false, true] {
            let exact_limits = ConversionLimits::builder()
                .operation_limits(
                    ConversionOperationLimits::builder()
                        .max_output_bytes(expected.len() as u64)
                        .build(),
                )
                .build();
            let mut exact_session = ConversionSession::new(&policy, &exact_limits);
            let (result, _, allocations) = measure_with_count(|| {
                if consume {
                    source.clone().into_target_in::<String>(&mut exact_session)
                } else {
                    source.to_in::<String>(&mut exact_session)
                }
            });
            assert_eq!(result.expect("exact output budget accepts text"), expected);
            assert_eq!(
                allocations, 1,
                "successful output should allocate one String"
            );
            assert_eq!(exact_session.output_bytes_used(), expected.len() as u64);

            for (budget, precharge) in [(0, 0), (expected.len() - 1, 0), (expected.len(), 1)] {
                let limits = ConversionLimits::builder()
                    .operation_limits(
                        ConversionOperationLimits::builder()
                            .max_output_bytes(budget as u64)
                            .build(),
                    )
                    .build();
                let mut session = ConversionSession::new(&policy, &limits);
                if precharge == 1 {
                    assert_eq!(
                        DataConverter::from("x").to_in::<String>(&mut session),
                        Ok(String::from("x"))
                    );
                }
                let committed = session.output_bytes_used();
                let (result, _, allocations) = measure_with_count(|| {
                    if consume {
                        source.clone().into_target_in::<String>(&mut session)
                    } else {
                        source.to_in::<String>(&mut session)
                    }
                });
                let error = result.expect_err("insufficient output budget rejects temporal text");
                assert_eq!(error.kind(), DataConversionErrorKind::LimitExceeded);
                assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
                assert_eq!(error.requested(), Some(expected.len() as u64));
                assert_eq!(error.remaining(), Some((budget - precharge) as u64));
                assert_eq!(session.output_bytes_used(), committed);
                assert_eq!(allocations, 0, "budget rejection must not allocate");
            }
        }
    }
}

/// Borrowed String rejection must not allocate a copy of the source payload.
#[test]
fn test_borrowed_string_rejection_does_not_copy_payload() {
    let input = "x".repeat(1024 * 1024);
    let policy = ConversionPolicy::default();
    let limits = output_limits();
    for consume in [false, true] {
        let source = DataConverter::from(input.as_str());
        let mut session = ConversionSession::new(&policy, &limits);
        let (result, maximum) = measure(|| {
            if consume {
                source.into_target_in::<String>(&mut session)
            } else {
                source.to_in::<String>(&mut session)
            }
        });
        let error = result.expect_err("the borrowed String exceeds the output budget");
        assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
        assert_eq!(session.output_bytes_used(), 0);
        assert!(maximum < 4096, "rejected String allocated {maximum} bytes");
    }
}

/// Parsing supported Instant spellings must not allocate a canonical buffer.
#[cfg(feature = "time")]
#[test]
fn test_instant_parse_does_not_allocate() {
    use time::format_description::well_known::Rfc3339;

    let cases = [
        ("2026-12-03T10:15:30Z", "2026-12-03T10:15:30Z"),
        ("2026-12-03t10:15:30z", "2026-12-03T10:15:30Z"),
        (
            "2026-12-03 10:15:30.123456789-00:30",
            "2026-12-03T10:45:30.123456789Z",
        ),
        (
            "2026-12-03T10:15:30.123456789+00:30",
            "2026-12-03T09:45:30.123456789Z",
        ),
    ];
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::default();

    for (text, expected_text) in cases {
        let expected = UtcDateTime::parse(expected_text, &Rfc3339).expect("valid UTC expectation");
        let warmup = DataConverter::from(text)
            .to::<UtcDateTime>()
            .expect("valid Instant text");
        assert_eq!(warmup, expected);

        for consume in [false, true] {
            let mut session = ConversionSession::new(&policy, &limits);
            let source = DataConverter::from(text);
            let (result, maximum) = measure(|| {
                if consume {
                    source.into_target_in::<UtcDateTime>(&mut session)
                } else {
                    source.to_in::<UtcDateTime>(&mut session)
                }
            });
            assert_eq!(result.expect("valid Instant conversion"), expected);
            assert_eq!(maximum, 0, "{text} requested {maximum} bytes");
            assert_eq!(session.items_used(), 1);
        }
    }
}

#[test]
fn test_unsplit_scalar_items_skip_delimiter_index_allocation() {
    let policy = CollectionConversionPolicy::builder()
        .split_scalar_strings(false)
        .delimiters(['甲', '乙', '丙', '丁', '戊', '己', '庚', '辛', '壬'])
        .build();
    let limits = CollectionConversionLimits::default();
    let input = "one完整输入";
    let ((items, cloned), maximum) = measure(|| {
        let items = policy.scalar_items(&limits, input);
        (items.clone(), items)
    });
    assert_eq!(maximum, 0, "unsplit construction requested {maximum} bytes");

    for mut iterator in [items, cloned] {
        let item = iterator.next().expect("one item").expect("valid item");
        assert_eq!(item.source_index, 0);
        assert_eq!(item.value, input);
        assert!(iterator.next().is_none());
    }
}

/// Big-number output preflight rejects before formatting the full value.
#[cfg(feature = "big-integer")]
#[test]
fn test_big_number_string_output_rejection_avoids_materialization() {
    let input = BigInt::from(1_u8) << 50_000_usize;
    let policy = ConversionPolicy::default();
    let limits = output_limits();
    for owned in [false, true] {
        for consume in [false, true] {
            let source = if owned {
                DataConverter::from(input.clone())
            } else {
                DataConverter::from(&input)
            };
            let mut session = ConversionSession::new(&policy, &limits);
            let (result, maximum) = measure(|| {
                if consume {
                    source.into_target_in::<String>(&mut session)
                } else {
                    source.to_in::<String>(&mut session)
                }
            });
            let error = result.expect_err("large number cannot fit eight output bytes");
            assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
            assert_eq!(error.used(), Some(0));
            assert_eq!(error.remaining(), Some(8));
            assert!(
                error
                    .requested()
                    .expect("preflight reports its lower bound")
                    > 8
            );
            assert_eq!(session.items_used(), 1);
            assert_eq!(session.output_bytes_used(), 0);
            assert!(maximum < 4096, "rejection allocated {maximum} bytes");
        }
    }
}

/// BigDecimal output preflight does not materialize its large coefficient.
#[cfg(feature = "big-decimal")]
#[test]
fn test_big_decimal_string_output_rejection_avoids_materialization() {
    let input = BigDecimal::new(BigInt::from(1_u8) << 50_000_usize, 0);
    let policy = ConversionPolicy::default();
    let limits = output_limits();
    for owned in [false, true] {
        for consume in [false, true] {
            let source = if owned {
                DataConverter::from(input.clone())
            } else {
                DataConverter::from(&input)
            };
            let mut session = ConversionSession::new(&policy, &limits);
            let (result, maximum) = measure(|| {
                if consume {
                    source.into_target_in::<String>(&mut session)
                } else {
                    source.to_in::<String>(&mut session)
                }
            });
            let error = result.expect_err("large decimal cannot fit eight output bytes");
            assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
            assert_eq!(error.used(), Some(0));
            assert_eq!(error.remaining(), Some(8));
            assert!(
                error
                    .requested()
                    .expect("preflight reports its lower bound")
                    > 8
            );
            assert_eq!(session.items_used(), 1);
            assert_eq!(session.output_bytes_used(), 0);
            assert!(maximum < 4096, "rejection allocated {maximum} bytes");
        }
    }
}

/// Positive-scale fixed-width rejection must avoid formatting the coefficient.
#[cfg(feature = "big-decimal")]
#[test]
fn test_positive_scale_fixed_integer_rejection_avoids_formatting() {
    let strict = ConversionPolicy::strict();
    let lossy = ConversionPolicy::lossy();
    let limits = ConversionLimits::default();
    for scale in [1_u64, 19] {
        for negative in [false, true] {
            let mut coefficient =
                (BigInt::from(1_u8) << 1_000_000_usize) * BigInt::from(10_u8).pow(scale as u32);
            if negative {
                coefficient = -coefficient;
            }
            let decimal = BigDecimal::new(coefficient, scale as i64);
            for policy in [&strict, &lossy] {
                for owned in [false, true] {
                    for consume in [false, true] {
                        let source = if owned {
                            DataConverter::from(decimal.clone())
                        } else {
                            DataConverter::from(&decimal)
                        };
                        let mut session = ConversionSession::new(policy, &limits);
                        let (result, maximum) = measure(|| {
                            if consume {
                                source.into_target_in::<u8>(&mut session)
                            } else {
                                source.to_in::<u8>(&mut session)
                            }
                        });
                        let error = result.expect_err("oversized positive-scale decimal must fail");
                        assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
                        assert_eq!(error.reason(), Some(&InvalidValueReason::OutOfRange));
                        assert_eq!(error.from_type(), Some(DataType::BigDecimal));
                        assert_eq!(error.to_type(), DataType::UInt8);
                        assert_eq!(session.items_used(), 1);
                        assert_eq!(session.output_bytes_used(), 0);
                        assert!(
                            maximum < 4096,
                            "scale {scale}, owned {owned}, consume {consume} allocated {maximum} bytes"
                        );
                    }
                }
            }
        }
    }
}

/// Positive-scale BigInteger rejection must avoid formatting the coefficient.
#[cfg(all(feature = "big-integer", feature = "big-decimal"))]
#[test]
fn test_positive_scale_big_integer_rejection_avoids_formatting() {
    let strict = ConversionPolicy::strict();
    let lossy = ConversionPolicy::lossy();
    let limits = ConversionLimits::builder()
        .numeric_limits(
            NumericConversionLimits::builder()
                .max_big_integer_digits(8)
                .build(),
        )
        .build();
    for scale in [1_u64, 19] {
        for negative in [false, true] {
            let mut coefficient =
                (BigInt::from(1_u8) << 1_000_000_usize) * BigInt::from(10_u8).pow(scale as u32);
            if negative {
                coefficient = -coefficient;
            }
            let decimal = BigDecimal::new(coefficient, scale as i64);
            for policy in [&strict, &lossy] {
                for owned in [false, true] {
                    for consume in [false, true] {
                        let source = if owned {
                            DataConverter::from(decimal.clone())
                        } else {
                            DataConverter::from(&decimal)
                        };
                        let mut session = ConversionSession::new(policy, &limits);
                        let (result, maximum) = measure(|| {
                            if consume {
                                source.into_target_in::<BigInt>(&mut session)
                            } else {
                                source.to_in::<BigInt>(&mut session)
                            }
                        });
                        let error = result.expect_err("oversized positive-scale decimal must fail");
                        assert!(
                            maximum < 4096,
                            "scale {scale}, owned {owned}, consume {consume} allocated {maximum} bytes"
                        );
                        assert_eq!(error.kind(), DataConversionErrorKind::LimitExceeded);
                        assert_eq!(error.resource(), Some(ConversionResource::BigIntegerDigits));
                        assert_eq!(error.configured_limit(), Some(8));
                        assert_eq!(error.from_type(), Some(DataType::BigDecimal));
                        assert_eq!(error.to_type(), DataType::BigInteger);
                        assert!(error.observed_lower_bound().expect("lower bound") > 8);
                        assert!(error.observed_lower_bound().expect("lower bound") <= 301_030);
                        assert_eq!(error.observation_is_exact(), Some(false));
                        assert_eq!(session.items_used(), 1);
                        assert_eq!(session.output_bytes_used(), 0);
                    }
                }
            }
        }
    }
}

/// BigDecimal fixed-integer rejection must avoid formatting its coefficient.
#[cfg(feature = "big-decimal")]
#[test]
fn test_decimal_fixed_integer_rejection_does_not_format_payload() {
    let coefficient = BigInt::from(1_u8) << 1_000_000_usize;
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::default();
    for coefficient in [coefficient.clone(), -coefficient] {
        for scale in [0_i64, -1] {
            let input = BigDecimal::new(coefficient.clone(), scale);
            for consume in [false, true] {
                let source = DataConverter::from(&input);
                let mut session = ConversionSession::new(&policy, &limits);
                let (result, maximum) = measure(|| {
                    if consume {
                        source.into_target_in::<u8>(&mut session)
                    } else {
                        source.to_in::<u8>(&mut session)
                    }
                });
                let error = result.expect_err("oversized decimal must fail");
                assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
                assert_eq!(error.reason(), Some(&InvalidValueReason::OutOfRange));
                assert_eq!(error.from_type(), Some(DataType::BigDecimal));
                assert_eq!(error.to_type(), DataType::UInt8);
                assert_eq!(session.items_used(), 1);
                assert_eq!(session.output_bytes_used(), 0);
                assert!(maximum < 4096, "rejection allocated {maximum} bytes");
            }
        }
    }
}

/// BigDecimal BigInteger rejection must avoid formatting its coefficient.
#[cfg(all(feature = "big-decimal", feature = "big-integer"))]
#[test]
fn test_decimal_big_integer_rejection_does_not_format_payload() {
    let coefficient = BigInt::from(1_u8) << 1_000_000_usize;
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .numeric_limits(
            NumericConversionLimits::builder()
                .max_big_integer_digits(8)
                .build(),
        )
        .build();
    for coefficient in [coefficient.clone(), -coefficient] {
        for scale in [0_i64, -1] {
            let input = BigDecimal::new(coefficient.clone(), scale);
            for consume in [false, true] {
                let source = DataConverter::from(&input);
                let mut session = ConversionSession::new(&policy, &limits);
                let (result, maximum) = measure(|| {
                    if consume {
                        source.into_target_in::<BigInt>(&mut session)
                    } else {
                        source.to_in::<BigInt>(&mut session)
                    }
                });
                let error = result.expect_err("decimal exceeds the eight-digit result budget");
                assert_eq!(error.kind(), DataConversionErrorKind::LimitExceeded);
                assert_eq!(error.resource(), Some(ConversionResource::BigIntegerDigits));
                assert_eq!(error.configured_limit(), Some(8));
                assert_eq!(error.from_type(), Some(DataType::BigDecimal));
                assert_eq!(error.to_type(), DataType::BigInteger);
                assert_eq!(error.observation_is_exact(), Some(false));
                assert!(error.observed_lower_bound().expect("lower bound exists") > 8);
                assert_eq!(session.items_used(), 1);
                assert_eq!(session.output_bytes_used(), 0);
                assert!(maximum < 4096, "rejection allocated {maximum} bytes");
            }
        }
    }
}

/// Borrowed URL rejection must not clone its serialized URL payload.
#[cfg(feature = "url")]
#[test]
fn test_borrowed_url_rejection_does_not_copy_payload() {
    let input = Url::parse(&format!("https://example.com/{}", "x".repeat(1024 * 1024)))
        .expect("the large test URL has a valid scheme, host, and path");
    let policy = ConversionPolicy::default();
    let limits = output_limits();
    for consume in [false, true] {
        let source = DataConverter::from(&input);
        let mut session = ConversionSession::new(&policy, &limits);
        let (result, maximum) = measure(|| {
            if consume {
                source.into_target_in::<String>(&mut session)
            } else {
                source.to_in::<String>(&mut session)
            }
        });
        let error = result.expect_err("the borrowed URL exceeds the output budget");
        assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
        assert_eq!(session.output_bytes_used(), 0);
        assert!(maximum < 4096, "rejected URL allocated {maximum} bytes");
    }
}

/// Obvious digit overflow must not format the full arbitrary-precision integer.
#[cfg(feature = "big-integer")]
#[test]
fn test_big_integer_rejection_does_not_format_payload() {
    let input = BigInt::from(1_u8) << 1_000_000_usize;
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .numeric_limits(
            NumericConversionLimits::builder()
                .max_big_integer_digits(8)
                .build(),
        )
        .build();
    for consume in [false, true] {
        let source = DataConverter::from(&input);
        let mut session = ConversionSession::new(&policy, &limits);
        let (result, maximum) = measure(|| {
            if consume {
                source.into_target_in::<BigInt>(&mut session)
            } else {
                source.to_in::<BigInt>(&mut session)
            }
        });
        let error = result.expect_err("the large BigInt exceeds the eight-digit budget");
        assert_eq!(error.resource(), Some(ConversionResource::BigIntegerDigits));
        assert_eq!(error.observation_is_exact(), Some(false));
        assert!(
            error
                .observed_lower_bound()
                .expect("digit-limit errors retain a lower bound")
                > 8
        );
        assert!(maximum < 4096, "rejected BigInt allocated {maximum} bytes");
    }
}

/// A generous digit budget must preserve allocation-free owned integer
/// conversion.
#[cfg(feature = "big-integer")]
#[test]
fn test_owned_big_integer_with_maximum_digit_limit_does_not_format_payload() {
    let input = BigInt::from(1_u8) << 1_000_000_usize;
    let expected = input.clone();
    let source = DataConverter::from(input);
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .numeric_limits(
            NumericConversionLimits::builder()
                .max_big_integer_digits(u64::MAX)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    let (result, maximum) = measure(|| source.into_target_in::<BigInt>(&mut session));
    assert_eq!(
        result.expect("the integer fits the maximum digit budget"),
        expected
    );
    assert_eq!(
        maximum, 0,
        "owned BigInt conversion allocated {maximum} bytes"
    );
}
