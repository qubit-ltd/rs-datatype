// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Fixed-width integer conversion tests.

use proptest::prop_assert_eq;
use proptest::proptest;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionPolicy;
use qubit_datatype::DataConversionErrorKind;
use qubit_datatype::DataConverter;
use qubit_datatype::FloatRoundingPolicy;
use qubit_datatype::InvalidValueReason;
use qubit_datatype::NumericConversionPolicy;

/// Verifies exact and lossy integer-to-f32 conversion at the mantissa boundary.
#[test]
fn test_integer_to_f32_checks_target_mantissa() {
    let source = DataConverter::from(16_777_217_u32);
    let error = source
        .to::<f32>()
        .expect_err("strict conversion must reject target-mantissa precision loss");
    assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
    assert_eq!(error.reason(), Some(&InvalidValueReason::PrecisionLoss));
    assert_eq!(
        source.to_with::<f32>(&ConversionPolicy::lossy(), ConversionLimits::default_ref()),
        Ok(16_777_216.0),
    );
}

/// Verifies negative integer-to-f32 conversion preserves the sign while
/// applying the target mantissa policy.
#[test]
fn test_negative_integer_to_f32_checks_target_mantissa() {
    let source = DataConverter::from(-16_777_217_i32);
    assert!(matches!(
        source.to::<f32>(),
        Err(error)
            if matches!(
                error.reason(),
                Some(InvalidValueReason::PrecisionLoss)
            )
    ));
    assert_eq!(
        source.to_with::<f32>(&ConversionPolicy::lossy(), ConversionLimits::default_ref()),
        Ok(-16_777_216.0),
    );
}

/// Verifies negative integer-to-f64 conversion applies the exact mantissa
/// policy before returning a rounded value.
#[test]
fn test_negative_integer_to_f64_checks_target_mantissa() {
    let source = DataConverter::from(-9_007_199_254_740_993_i64);
    assert!(matches!(
        source.to::<f64>(),
        Err(error)
            if matches!(
                error.reason(),
                Some(InvalidValueReason::PrecisionLoss)
            )
    ));
    assert_eq!(
        source.to_with::<f64>(&ConversionPolicy::lossy(), ConversionLimits::default_ref()),
        Ok(-9_007_199_254_740_992.0),
    );
}

/// Verifies integer-to-f32 overflow is rejected before lossy rounding can be
/// applied.
#[test]
fn test_integer_to_f32_rejects_overflow() {
    let error = DataConverter::from(u128::MAX)
        .to_with::<f32>(&ConversionPolicy::lossy(), ConversionLimits::default_ref())
        .expect_err("u128::MAX must overflow f32");

    assert!(matches!(error.reason(), Some(InvalidValueReason::OutOfRange)));
}

/// Verifies numeric-to-float rounding can be enabled independently.
#[test]
fn test_numeric_to_float_rounding_is_independent() {
    let options = ConversionPolicy::builder()
        .numeric_policy(
            NumericConversionPolicy::builder()
                .numeric_to_float(FloatRoundingPolicy::NearestEven)
                .build(),
        )
        .build();

    assert_eq!(
        DataConverter::from(16_777_217_u32).to_with::<f32>(&options, ConversionLimits::default_ref()),
        Ok(16_777_216.0),
    );
    let text_to_float_error = DataConverter::from("0.1")
        .to_with::<f32>(&options, ConversionLimits::default_ref())
        .expect_err("numeric-to-float rounding must not permit text precision loss");
    assert_eq!(
        text_to_float_error.kind(),
        DataConversionErrorKind::InvalidValue
    );
    assert_eq!(
        text_to_float_error.reason(),
        Some(&InvalidValueReason::PrecisionLoss)
    );
    let text_to_integer_error = DataConverter::from("3.9")
        .to_with::<i32>(&options, ConversionLimits::default_ref())
        .expect_err("numeric-to-integer rounding must not permit text precision loss");
    assert_eq!(
        text_to_integer_error.kind(),
        DataConversionErrorKind::InvalidValue
    );
    assert_eq!(
        text_to_integer_error.reason(),
        Some(&InvalidValueReason::PrecisionLoss)
    );
}

/// Verifies float sources preserve exact representable integer values.
#[test]
fn test_float_to_integer_preserves_exact_binary_integer() {
    assert_eq!(DataConverter::from(2_f64.powi(100)).to::<u128>(), Ok(1_u128 << 100),);
    assert_eq!(DataConverter::from(2_f32.powi(100)).to::<u128>(), Ok(1_u128 << 100),);
    assert_eq!(DataConverter::from(-2_f64.powi(100)).to::<i128>(), Ok(-(1_i128 << 100)),);
    assert_eq!(DataConverter::from(-2_f64.powi(127)).to::<i128>(), Ok(i128::MIN),);
    let error = DataConverter::from(2_f64.powi(128))
        .to::<u128>()
        .expect_err("2^128 is outside the u128 range");
    assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
    assert_eq!(error.reason(), Some(&InvalidValueReason::OutOfRange));
}

proptest! {
    /// Verifies every representable integer power of two reaches `u128` exactly.
    #[test]
    fn test_float_to_integer_preserves_representable_powers_of_two(
        exponent in 0_i32..128,
    ) {
        let expected = 1_u128 << exponent;
        prop_assert_eq!(
            DataConverter::from(2_f64.powi(exponent)).to::<u128>(),
            Ok(expected),
        );
    }
}
