// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Regression cases for sticky-bit rounding of large integer projections.

use num_bigint::BigInt;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionPolicy;
use qubit_datatype::DataConverter;
use qubit_datatype::InvalidValueReason;

/// Verifies guard and sticky bits round a 129-bit tie neighborhood correctly.
#[test]
fn test_bigint_f64_sticky_rounding_and_strict_errors() {
    let base = BigInt::from(1_u8) << 128_usize;
    let half_ulp = BigInt::from(1_u8) << 75_usize;
    let epsilon = BigInt::from(1_u8) << 63_usize;
    let tie = &base + &half_ulp;
    let policy = ConversionPolicy::lossy();
    let limits = ConversionLimits::default();

    for (value, expected) in [
        (&tie - &epsilon, 0x47f0_0000_0000_0000_u64),
        (tie.clone(), 0x47f0_0000_0000_0000),
        (&tie + &epsilon, 0x47f0_0000_0000_0001),
    ] {
        for signed in [value.clone(), -value] {
            let expected = if signed.sign() == num_bigint::Sign::Minus {
                expected | (1_u64 << 63)
            } else {
                expected
            };
            let actual = DataConverter::from(&signed)
                .to_with::<f64>(&policy, &limits)
                .expect("nearest-even conversion should be finite");
            assert_eq!(actual.to_bits(), expected, "source: {signed}");
            let strict = DataConverter::from(&signed).to::<f64>();
            assert_eq!(
                strict
                    .expect_err("inexact integer must fail strict conversion")
                    .reason(),
                Some(&InvalidValueReason::PrecisionLoss)
            );
            let consumed = DataConverter::from(signed.clone())
                .to_with::<f64>(&policy, &limits)
                .expect("owned nearest-even conversion should be finite");
            assert_eq!(consumed.to_bits(), expected);
        }
    }
}

/// Verifies the finite overflow boundary rounds once and reports infinity as
/// range failure.
#[test]
fn test_bigint_f64_maximum_finite_and_overflow_boundary() {
    let maximum = (BigInt::from(1_u8) << 1024_usize) - (BigInt::from(1_u8) << 971_usize);
    let halfway = &maximum + (BigInt::from(1_u8) << 970_usize);
    let policy = ConversionPolicy::lossy();
    let limits = ConversionLimits::default();

    let actual = DataConverter::from(&maximum)
        .to_with::<f64>(&policy, &limits)
        .expect("maximum finite integer must remain finite");
    assert_eq!(actual.to_bits(), f64::MAX.to_bits());

    let error = DataConverter::from(&halfway)
        .to_with::<f64>(&policy, &limits)
        .expect_err("rounding at overflow midpoint must report out of range");
    assert_eq!(error.reason(), Some(&InvalidValueReason::OutOfRange));
}
