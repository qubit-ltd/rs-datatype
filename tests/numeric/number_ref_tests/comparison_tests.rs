// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================

use std::cmp::Ordering;
#[cfg(feature = "big-decimal")]
use std::str::FromStr;

#[cfg(feature = "big-decimal")]
use bigdecimal::BigDecimal;
#[cfg(feature = "big-decimal")]
use bigdecimal::FromPrimitive;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
use num_bigint::BigInt;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
use num_rational::BigRational;
#[cfg(all(feature = "big-integer", feature = "big-decimal"))]
use num_traits::ToPrimitive;
use proptest::arbitrary::any;
use proptest::prop_assert_eq;
use proptest::prop_assert_ne;
use proptest::proptest;
use proptest::test_runner::Config as ProptestConfig;
#[cfg(all(feature = "converter", feature = "big-decimal"))]
use qubit_datatype::DataConverter;
use qubit_datatype::NumberRef;
use qubit_datatype::NumericComparisonPolicy;

/// Compares two number views through the public method API.
fn compare_numbers(left: NumberRef<'_>, right: NumberRef<'_>, policy: NumericComparisonPolicy) -> Option<Ordering> {
    left.compare(right, policy)
}

/// Asserts an exact ordering and its reverse-direction symmetry.
fn assert_exact(left: NumberRef<'_>, right: NumberRef<'_>, expected: Option<Ordering>) {
    assert_eq!(compare_numbers(left, right, NumericComparisonPolicy::Exact), expected);
    assert_eq!(
        compare_numbers(right, left, NumericComparisonPolicy::Exact),
        expected.map(Ordering::reverse)
    );
}

/// Constructs a finite `f64` from independently generated IEEE-754 fields.
///
/// # Parameters
///
/// * `sign` - Whether to set the sign bit.
/// * `exponent` - An encoded finite exponent below `0x7ff`.
/// * `fraction` - The low 52 bits of the significand.
///
/// # Returns
///
/// The finite value represented by the supplied fields.
///
/// # Panics
///
/// Panics in debug builds if `exponent` encodes a non-finite value.
fn finite_f64(sign: bool, exponent: u16, fraction: u64) -> f64 {
    debug_assert!(exponent < 0x7ff);
    let sign = u64::from(sign) << 63;
    let exponent = u64::from(exponent) << 52;
    let fraction = fraction & ((1_u64 << 52) - 1);
    f64::from_bits(sign | exponent | fraction)
}

/// Decodes a finite IEEE-754 `f64` into an independent exact rational oracle.
///
/// # Parameters
///
/// * `value` - The finite floating-point value to decode.
///
/// # Returns
///
/// A rational with exactly the same mathematical value as `value`.
///
/// # Panics
///
/// Panics if `value` is NaN or infinite.
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
fn finite_f64_to_rational(value: f64) -> BigRational {
    assert!(value.is_finite(), "the rational oracle requires a finite f64");
    let bits = value.to_bits();
    let negative = bits >> 63 != 0;
    let encoded_exponent = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1_u64 << 52) - 1);
    let (significand, binary_exponent) = if encoded_exponent == 0 {
        (fraction, -1074)
    } else {
        ((1_u64 << 52) | fraction, encoded_exponent - 1023 - 52)
    };
    let mut numerator = BigInt::from(significand);
    if negative {
        numerator = -numerator;
    }
    if binary_exponent >= 0 {
        BigRational::from_integer(numerator << (binary_exponent as usize))
    } else {
        BigRational::new(numerator, BigInt::from(1_u8) << ((-binary_exponent) as usize))
    }
}

/// Converts bounded `BigDecimal` parts into an independent rational oracle.
///
/// # Parameters
///
/// * `coefficient` - The signed decimal coefficient.
/// * `scale` - The bounded power-of-ten scale used by `BigDecimal`.
///
/// # Returns
///
/// The rational value represented by `coefficient * 10^-scale`.
#[cfg(feature = "big-decimal")]
fn decimal_parts_to_rational(coefficient: i64, scale: i64) -> BigRational {
    let coefficient = BigInt::from(coefficient);
    let factor = BigInt::from(10_u8).pow(scale.unsigned_abs() as u32);
    if scale >= 0 {
        BigRational::new(coefficient, factor)
    } else {
        BigRational::from_integer(coefficient * factor)
    }
}

/// Converts any BigDecimal coefficient and scale into an independent rational.
#[cfg(all(feature = "big-decimal", feature = "big-integer"))]
fn decimal_to_rational(value: &BigDecimal) -> BigRational {
    let (coefficient, scale) = value.as_bigint_and_scale();
    let coefficient = coefficient.into_owned();
    let factor = BigInt::from(10_u8).pow(scale.unsigned_abs() as u32);
    if scale >= 0 {
        BigRational::new(coefficient, factor)
    } else {
        BigRational::from_integer(coefficient * factor)
    }
}

/// Covers exact fixed-width boundaries without integer-to-float projection.
#[test]
fn test_number_ref_comparison_exact_fixed_boundaries() {
    assert_exact(
        NumberRef::from(i128::MIN),
        NumberRef::from(u128::MAX),
        Some(Ordering::Less),
    );
    #[cfg(feature = "big-integer")]
    {
        let exact: BigInt = BigInt::from(1_u8) << 53;
        let below: BigInt = &exact - BigInt::from(1_u8);
        let above: BigInt = &exact + BigInt::from(1_u8);
        let float = NumberRef::from((1_u64 << 53) as f64);
        assert_exact(NumberRef::from(&below), float, Some(Ordering::Less));
        assert_exact(NumberRef::from(&exact), float, Some(Ordering::Equal));
        assert_exact(NumberRef::from(&above), float, Some(Ordering::Greater));

        let negative_below = -below;
        let negative_exact = -exact;
        let negative_above = -above;
        let negative_float = NumberRef::from(-((1_u64 << 53) as f64));
        assert_exact(
            NumberRef::from(&negative_below),
            negative_float,
            Some(Ordering::Greater),
        );
        assert_exact(NumberRef::from(&negative_exact), negative_float, Some(Ordering::Equal));
        assert_exact(NumberRef::from(&negative_above), negative_float, Some(Ordering::Less));
    }
    assert_exact(
        NumberRef::from((1_u64 << 53) + 1),
        NumberRef::from((1_u64 << 53) as f64),
        Some(Ordering::Greater),
    );
    assert_exact(
        NumberRef::from((1_u32 << 24) + 1),
        NumberRef::from((1_u32 << 24) as f32),
        Some(Ordering::Greater),
    );
    assert_exact(NumberRef::from(1_i32), NumberRef::from(1.5_f64), Some(Ordering::Less));
    assert_exact(
        NumberRef::from(-0.0_f64),
        NumberRef::from(0.0_f64),
        Some(Ordering::Equal),
    );
    assert_exact(
        NumberRef::from(f64::NEG_INFINITY),
        NumberRef::from(i8::MIN),
        Some(Ordering::Less),
    );
    assert_exact(
        NumberRef::from(f32::INFINITY),
        NumberRef::from(u128::MAX),
        Some(Ordering::Greater),
    );
    assert_exact(
        NumberRef::from(f32::NEG_INFINITY),
        NumberRef::from(f64::INFINITY),
        Some(Ordering::Less),
    );
    assert_exact(
        NumberRef::from(f32::INFINITY),
        NumberRef::from(f64::INFINITY),
        Some(Ordering::Equal),
    );

    for value in [
        NumberRef::from(1_i8),
        NumberRef::from(1_i16),
        NumberRef::from(1_i32),
        NumberRef::from(1_i64),
        NumberRef::from(1_i128),
        NumberRef::from(1_u8),
        NumberRef::from(1_u16),
        NumberRef::from(1_u32),
        NumberRef::from(1_u64),
        NumberRef::from(1_u128),
        NumberRef::from(1.0_f32),
        NumberRef::from(1.0_f64),
    ] {
        assert_exact(value, NumberRef::from(1_i8), Some(Ordering::Equal));
    }
    assert_exact(
        NumberRef::from(f32::from_bits(1)),
        NumberRef::from(0_i8),
        Some(Ordering::Greater),
    );
    assert_exact(
        NumberRef::from(-f64::from_bits(1)),
        NumberRef::from(0_i8),
        Some(Ordering::Less),
    );
    assert_exact(
        NumberRef::from(4.0_f64),
        NumberRef::from(2.0_f64),
        Some(Ordering::Greater),
    );
    assert_exact(
        NumberRef::from(-4.0_f64),
        NumberRef::from(-2.0_f64),
        Some(Ordering::Less),
    );
}

/// Verifies that every NaN payload is unordered.
#[test]
fn test_number_ref_comparison_rejects_nan() {
    for nan in [
        f64::from_bits(0x7ff8_0000_0000_0001),
        f64::from_bits(0x7fff_ffff_ffff_ffff),
    ] {
        assert_exact(NumberRef::from(nan), NumberRef::from(nan), None);
        assert_exact(NumberRef::from(nan), NumberRef::from(0_i8), None);
    }
}

/// Verifies approximate projection only changes float-participating pairs.
#[test]
fn test_number_ref_comparison_approximate_policy() {
    assert_eq!(
        compare_numbers(
            NumberRef::from((1_u64 << 53) + 1),
            NumberRef::from((1_u64 << 53) as f64),
            NumericComparisonPolicy::Approximate,
        ),
        Some(Ordering::Equal)
    );
    #[cfg(feature = "big-integer")]
    {
        let integer: BigInt = (BigInt::from(1_u8) << 53) | BigInt::from(1_u8);
        let integer = NumberRef::from(&integer);
        let float = NumberRef::from((1_u64 << 53) as f64);
        assert_eq!(
            compare_numbers(integer, float, NumericComparisonPolicy::Exact),
            Some(Ordering::Greater)
        );
        assert_eq!(
            compare_numbers(integer, float, NumericComparisonPolicy::Approximate),
            Some(Ordering::Equal)
        );
    }
    assert_eq!(
        compare_numbers(
            NumberRef::from(u128::MAX - 1),
            NumberRef::from(u128::MAX),
            NumericComparisonPolicy::Approximate,
        ),
        Some(Ordering::Less)
    );

    for value in [
        NumberRef::from(0_i8),
        NumberRef::from(0_i16),
        NumberRef::from(0_i32),
        NumberRef::from(0_i64),
        NumberRef::from(0_i128),
        NumberRef::from(0_u8),
        NumberRef::from(0_u16),
        NumberRef::from(0_u32),
        NumberRef::from(0_u64),
        NumberRef::from(0_u128),
        NumberRef::from(0.0_f32),
        NumberRef::from(0.0_f64),
    ] {
        assert_eq!(
            compare_numbers(value, NumberRef::from(0.0_f64), NumericComparisonPolicy::Approximate,),
            Some(Ordering::Equal)
        );
    }
}

/// Verifies extreme decimal scales safely fall back to exact comparison.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_approximate_extreme_scale() {
    let coefficient = BigInt::from(10_u8).pow(50);
    let cases = [
        (coefficient.clone(), i64::MIN, Ordering::Greater),
        (-coefficient.clone(), i64::MIN, Ordering::Less),
        (coefficient.clone(), i64::MIN + 19, Ordering::Greater),
        (coefficient, i64::MAX, Ordering::Less),
        (BigInt::from(0_u8), i64::MIN, Ordering::Less),
    ];
    for (coefficient, scale, expected) in cases {
        let decimal = BigDecimal::new(coefficient, scale);
        let left = NumberRef::from(&decimal);
        let right = NumberRef::from(1.0_f64);
        for policy in [NumericComparisonPolicy::Approximate, NumericComparisonPolicy::Exact] {
            assert_eq!(
                left.compare(right, policy),
                Some(expected),
                "scale={scale}, policy={policy:?}"
            );
            assert_eq!(
                right.compare(left, policy),
                Some(expected.reverse()),
                "scale={scale}, policy={policy:?}"
            );
        }
    }
}

/// Preserves exact ordering when a decimal is far outside the finite float
/// range.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_approximate_large_decimal_projection_falls_back_exactly() {
    let coefficient = BigInt::from(1_u8) << 8_192_usize;
    for scale in [1_000_i64, -1_000, 0] {
        let decimal = BigDecimal::new(coefficient.clone(), scale);
        let decimal_ref = NumberRef::from(&decimal);
        let zero_ref = NumberRef::from(0.0_f64);
        for (left, right, expected) in [
            (decimal_ref, zero_ref, Ordering::Greater),
            (zero_ref, decimal_ref, Ordering::Less),
        ] {
            for policy in [NumericComparisonPolicy::Approximate, NumericComparisonPolicy::Exact] {
                assert_eq!(
                    compare_numbers(left, right, policy),
                    Some(expected),
                    "scale={scale}, policy={policy:?}"
                );
            }
        }
    }
}

/// Covers both sides of the conservative finite-`f64` exponent boundary.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_approximate_decimal_projection_exponent_boundary() {
    let cases = [
        (BigDecimal::new(BigInt::from(1_u8) << 1_027_usize, 1), Ordering::Less),
        (BigDecimal::new(BigInt::from(1_u8) << 1_028_usize, 1), Ordering::Greater),
        (BigDecimal::new(BigInt::from(1_u8) << 1_020_usize, -1), Ordering::Less),
        (
            BigDecimal::new(BigInt::from(1_u8) << 1_021_usize, -1),
            Ordering::Greater,
        ),
    ];
    let maximum = NumberRef::from(f64::MAX);
    for (decimal, expected) in cases {
        let decimal = NumberRef::from(&decimal);
        for policy in [NumericComparisonPolicy::Approximate, NumericComparisonPolicy::Exact] {
            assert_eq!(decimal.compare(maximum, policy), Some(expected), "policy={policy:?}");
            assert_eq!(
                maximum.compare(decimal, policy),
                Some(expected.reverse()),
                "policy={policy:?}"
            );
        }
    }
}

/// Covers both sides of the conservative positive-scale overflow threshold.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_approximate_decimal_positive_scale_overflow_bound() {
    // b=1029 and s=1 clears the integer threshold; b=1028 remains below it.
    let cases = [
        (BigDecimal::new(BigInt::from(1_u8) << 1_027_usize, 1), Ordering::Less),
        (BigDecimal::new(BigInt::from(1_u8) << 1_028_usize, 1), Ordering::Greater),
    ];
    for (decimal, expected) in cases {
        let decimal = NumberRef::from(&decimal);
        let maximum = NumberRef::from(f64::MAX);
        for policy in [NumericComparisonPolicy::Exact, NumericComparisonPolicy::Approximate] {
            assert_eq!(decimal.compare(maximum, policy), Some(expected), "{policy:?}");
            assert_eq!(maximum.compare(decimal, policy), Some(expected.reverse()), "{policy:?}");
        }
    }
}

/// Checks decimal underflow, non-finite operands, and lossy successful
/// projection.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_approximate_decimal_projection_edge_cases() {
    let underflow = BigDecimal::new(BigInt::from(1_u8), 324);
    let tiny = NumberRef::from(&underflow);
    let zero = NumberRef::from(0.0_f64);
    assert_eq!(
        tiny.compare(zero, NumericComparisonPolicy::Exact),
        Some(Ordering::Greater)
    );
    assert_eq!(
        tiny.compare(zero, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
    assert_eq!(
        zero.compare(tiny, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
    assert_eq!(
        tiny.compare(NumberRef::from(f64::INFINITY), NumericComparisonPolicy::Approximate),
        Some(Ordering::Less)
    );
    assert_eq!(
        tiny.compare(NumberRef::from(f64::NEG_INFINITY), NumericComparisonPolicy::Approximate),
        Some(Ordering::Greater)
    );
    assert_eq!(
        tiny.compare(NumberRef::from(f64::NAN), NumericComparisonPolicy::Approximate),
        None
    );

    let coefficient = (BigInt::from(1_u8) << 53_usize) + BigInt::from(1_u8);
    let distinguishable = BigDecimal::new(coefficient, 0);
    let rounded = NumberRef::from((1_u64 << 53) as f64);
    assert_eq!(
        NumberRef::from(&distinguishable).compare(rounded, NumericComparisonPolicy::Exact),
        Some(Ordering::Greater)
    );
    assert_eq!(
        NumberRef::from(&distinguishable).compare(rounded, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
}

/// Checks correctly rounded positive-scale decimal projection at f64 ties.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_approximate_decimal_projection_midpoints_and_neighbors() {
    let epsilon = BigDecimal::from_str("1e-100").expect("valid epsilon");
    for (lower_bits, upper_bits) in [
        (0x3ff0_0000_0000_0000_u64, 0x3ff0_0000_0000_0001_u64),
        (0x3ff0_0000_0000_0001_u64, 0x3ff0_0000_0000_0002_u64),
    ] {
        let lower = BigDecimal::from_f64(f64::from_bits(lower_bits)).expect("finite lower");
        let upper = BigDecimal::from_f64(f64::from_bits(upper_bits)).expect("finite upper");
        let midpoint = (&lower + &upper) * BigDecimal::new(5.into(), 1);
        let tie_bits = if lower_bits & 1 == 0 { lower_bits } else { upper_bits };
        for (value, rounded_bits) in [
            (&midpoint - &epsilon, lower_bits),
            (midpoint.clone(), tie_bits),
            (&midpoint + &epsilon, upper_bits),
        ] {
            let negative = -value.clone();
            for (value, expected_bits) in [
                (&value, rounded_bits),
                (&negative, rounded_bits | 0x8000_0000_0000_0000),
            ] {
                let decimal = NumberRef::from(value);
                let expected = NumberRef::from(f64::from_bits(expected_bits));
                assert_eq!(
                    decimal.compare(expected, NumericComparisonPolicy::Approximate),
                    Some(Ordering::Equal)
                );
                assert_eq!(
                    expected.compare(decimal, NumericComparisonPolicy::Approximate),
                    Some(Ordering::Equal)
                );
            }
        }
    }
}

/// Covers the one-ULP projection counterexample, equivalent decimal scales,
/// and underflow at subnormal and extreme scale boundaries.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_approximate_decimal_projection_ulp_and_underflow() {
    let one_plus_ulp =
        BigDecimal::from_str("1.0000000000000002220446049250313080847263336181640625")
            .expect("exact one-plus-ULP decimal");
    let expected = NumberRef::from(f64::from_bits(0x3ff0_0000_0000_0001));
    let one_plus_ulp = NumberRef::from(&one_plus_ulp);
    assert_eq!(
        one_plus_ulp.compare(expected, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
    assert_eq!(
        expected.compare(one_plus_ulp, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );

    let n = (BigInt::from(1_u8) << 200_usize)
        + (BigInt::from(1_u8) << 147_usize)
        + BigInt::from(1_u8);
    let integer_scale = BigDecimal::new(n.clone(), 0);
    let positive_scale = BigDecimal::new(10 * n, 1);
    assert_eq!(integer_scale, positive_scale);
    let rounded = NumberRef::from(f64::from_bits(2.0_f64.powi(200).to_bits() + 1));
    assert_eq!(
        NumberRef::from(&integer_scale).compare(rounded, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
    assert_eq!(
        NumberRef::from(&positive_scale).compare(rounded, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );

    let epsilon = BigDecimal::from_str("1e-400").expect("valid tiny epsilon");
    let smallest_subnormal = BigDecimal::from_f64(f64::from_bits(1)).expect("finite subnormal");
    let zero_subnormal_midpoint = &smallest_subnormal * BigDecimal::new(5.into(), 1);
    for (decimal, expected_bits) in [
        (&zero_subnormal_midpoint - &epsilon, 0_u64),
        (zero_subnormal_midpoint.clone(), 0_u64),
        (&zero_subnormal_midpoint + &epsilon, 1_u64),
    ] {
        let decimal = NumberRef::from(&decimal);
        let expected = NumberRef::from(f64::from_bits(expected_bits));
        assert_eq!(
            decimal.compare(expected, NumericComparisonPolicy::Approximate),
            Some(Ordering::Equal)
        );
        assert_eq!(
            expected.compare(decimal, NumericComparisonPolicy::Approximate),
            Some(Ordering::Equal)
        );
    }

    let zero = NumberRef::from(0.0_f64);
    for scale in [2_147_483_647_i64, 2_147_483_648, 2_147_483_649, i64::MAX] {
        let tiny = BigDecimal::new(BigInt::from(1_u8), scale);
        let tiny = NumberRef::from(&tiny);
        assert_eq!(
            tiny.compare(zero, NumericComparisonPolicy::Approximate),
            Some(Ordering::Equal),
            "scale={scale}"
        );
        assert_eq!(
            zero.compare(tiny, NumericComparisonPolicy::Approximate),
            Some(Ordering::Equal),
            "scale={scale}"
        );
    }
}

/// Confirms default conversion accepts the scientific forms used by the
/// overflow samples.
#[cfg(all(feature = "converter", feature = "big-decimal"))]
#[test]
fn test_number_ref_overflow_decimal_scientific_text_is_convertible() {
    for (bits, scale) in [(13_000_usize, 3_100_i64), (50_000, 13_000)] {
        let coefficient = BigInt::from(1_u8) << bits;
        let decimal = BigDecimal::new(coefficient.clone(), scale);
        let scientific = format!("{coefficient}e-{scale}");
        let converted = DataConverter::from(scientific.as_str())
            .to::<BigDecimal>()
            .expect("default converter should parse the scientific decimal");
        assert_eq!(converted, decimal, "bits={bits}, scale={scale}");
    }
}

/// Characterizes the pair-dependent, non-transitive approximate projection.
#[test]
fn test_number_ref_comparison_approximate_is_not_transitive() {
    let lower = NumberRef::from(1_u64 << 53);
    let projected = NumberRef::from((1_u64 << 53) as f64);
    let upper = NumberRef::from((1_u64 << 53) + 1);
    assert_eq!(
        compare_numbers(lower, projected, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
    assert_eq!(
        compare_numbers(projected, upper, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
    assert_eq!(
        compare_numbers(lower, upper, NumericComparisonPolicy::Approximate),
        Some(Ordering::Less)
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Checks exact signed/unsigned ordering against primitive integer ordering.
    #[test]
    fn test_number_ref_comparison_exact_signed_unsigned_property(
        signed in any::<i128>(),
        unsigned in any::<u128>(),
    ) {
        let expected = if signed < 0 {
            Ordering::Less
        } else {
            (signed as u128).cmp(&unsigned)
        };
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(signed),
                NumberRef::from(unsigned),
                NumericComparisonPolicy::Exact,
            ),
            Some(expected),
        );
    }

    /// Checks exact comparisons are antisymmetric across integer and float forms.
    #[test]
    fn test_number_ref_comparison_exact_antisymmetry_property(
        integer in any::<i128>(),
        sign in any::<bool>(),
        exponent in 0_u16..0x7ff,
        fraction in 0_u64..(1_u64 << 52),
    ) {
        let float = finite_f64(sign, exponent, fraction);
        let forward = compare_numbers(
            NumberRef::from(integer),
            NumberRef::from(float),
            NumericComparisonPolicy::Exact,
        );
        let reverse = compare_numbers(
            NumberRef::from(float),
            NumberRef::from(integer),
            NumericComparisonPolicy::Exact,
        );
        prop_assert_eq!(forward, reverse.map(Ordering::reverse));
    }

    /// Checks exact comparison transitivity across three direct representations.
    #[test]
    fn test_number_ref_comparison_exact_transitivity_property(
        signed in any::<i128>(),
        unsigned in any::<u128>(),
        sign in any::<bool>(),
        exponent in 0_u16..0x7ff,
        fraction in 0_u64..(1_u64 << 52),
    ) {
        let float = finite_f64(sign, exponent, fraction);
        let left = NumberRef::from(signed);
        let middle = NumberRef::from(float);
        let right = NumberRef::from(unsigned);
        let left_middle = compare_numbers(left, middle, NumericComparisonPolicy::Exact)
            .expect("generated finite values must be ordered");
        let middle_right = compare_numbers(middle, right, NumericComparisonPolicy::Exact)
            .expect("generated finite values must be ordered");
        if left_middle != Ordering::Greater && middle_right != Ordering::Greater {
            prop_assert_ne!(
                compare_numbers(left, right, NumericComparisonPolicy::Exact),
                Some(Ordering::Greater),
            );
        }
    }

    /// Checks same-representation exact comparisons against native ordering.
    #[test]
    fn test_number_ref_comparison_exact_native_agreement_property(
        left_signed in any::<i128>(),
        right_signed in any::<i128>(),
        left_unsigned in any::<u128>(),
        right_unsigned in any::<u128>(),
        left_sign in any::<bool>(),
        left_exponent in 0_u16..0x7ff,
        left_fraction in 0_u64..(1_u64 << 52),
        right_sign in any::<bool>(),
        right_exponent in 0_u16..0x7ff,
        right_fraction in 0_u64..(1_u64 << 52),
    ) {
        let left_float = finite_f64(left_sign, left_exponent, left_fraction);
        let right_float = finite_f64(right_sign, right_exponent, right_fraction);
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(left_signed),
                NumberRef::from(right_signed),
                NumericComparisonPolicy::Exact,
            ),
            Some(left_signed.cmp(&right_signed)),
        );
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(left_unsigned),
                NumberRef::from(right_unsigned),
                NumericComparisonPolicy::Exact,
            ),
            Some(left_unsigned.cmp(&right_unsigned)),
        );
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(left_float),
                NumberRef::from(right_float),
                NumericComparisonPolicy::Exact,
            ),
            left_float.partial_cmp(&right_float),
        );
    }

    /// Checks integer/finite-float comparisons against an independent rational oracle.
    #[cfg(any(feature = "big-integer", feature = "big-decimal"))]
    #[test]
    fn test_number_ref_comparison_exact_integer_float_oracle_property(
        integer in any::<i128>(),
        sign in any::<bool>(),
        exponent in 0_u16..0x7ff,
        fraction in 0_u64..(1_u64 << 52),
    ) {
        let float = finite_f64(sign, exponent, fraction);
        let expected = BigRational::from_integer(BigInt::from(integer))
            .cmp(&finite_f64_to_rational(float));
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(integer),
                NumberRef::from(float),
                NumericComparisonPolicy::Exact,
            ),
            Some(expected),
        );
    }

    /// Checks arbitrary-precision integer/float ordering against an
    /// independently decoded rational oracle.
    #[cfg(feature = "big-integer")]
    #[test]
    fn test_number_ref_comparison_exact_big_integer_float_oracle_property(
        coefficient in any::<i128>(),
        shift in 0_u32..1600,
        sign in any::<bool>(),
        exponent in 0_u16..0x7ff,
        fraction in 0_u64..(1_u64 << 52),
    ) {
        let integer = BigInt::from(coefficient) << shift;
        let float = finite_f64(sign, exponent, fraction);
        let expected = BigRational::from_integer(integer.clone())
            .cmp(&finite_f64_to_rational(float));
        let integer_ref = NumberRef::from(&integer);
        let float_ref = NumberRef::from(float);
        prop_assert_eq!(
            compare_numbers(integer_ref, float_ref, NumericComparisonPolicy::Exact),
            Some(expected),
        );
        prop_assert_eq!(
            compare_numbers(float_ref, integer_ref, NumericComparisonPolicy::Exact),
            Some(expected.reverse()),
        );
    }

    /// Checks arbitrary-precision integer/f32 ordering against the same
    /// independently decoded rational oracle.
    #[cfg(feature = "big-integer")]
    #[test]
    fn test_number_ref_comparison_exact_big_integer_f32_oracle_property(
        coefficient in any::<i128>(),
        shift in 0_u32..1600,
        sign in any::<bool>(),
        exponent in 0_u32..255,
        fraction in any::<u32>(),
    ) {
        let integer = BigInt::from(coefficient) << shift;
        let sign = u32::from(sign) << 31;
        let exponent = exponent << 23;
        let fraction = fraction & ((1_u32 << 23) - 1);
        let float = f32::from_bits(sign | exponent | fraction);
        let expected = BigRational::from_integer(integer.clone())
            .cmp(&finite_f64_to_rational(f64::from(float)));
        let integer_ref = NumberRef::from(&integer);
        let float_ref = NumberRef::from(float);
        prop_assert_eq!(
            compare_numbers(integer_ref, float_ref, NumericComparisonPolicy::Exact),
            Some(expected),
        );
        prop_assert_eq!(
            compare_numbers(float_ref, integer_ref, NumericComparisonPolicy::Exact),
            Some(expected.reverse()),
        );
    }

    /// Checks bounded arbitrary-precision coefficients and decimal scales.
    #[cfg(all(feature = "big-integer", feature = "big-decimal"))]
    #[test]
    fn test_number_ref_comparison_exact_big_number_oracle_property(
        integer_coefficient in -1_000_000_i64..=1_000_000,
        decimal_coefficient in -1_000_000_i64..=1_000_000,
        decimal_scale in -32_i64..=32,
    ) {
        let integer = BigInt::from(integer_coefficient);
        let decimal = BigDecimal::new(BigInt::from(decimal_coefficient), decimal_scale);
        let expected = BigRational::from_integer(BigInt::from(integer_coefficient))
            .cmp(&decimal_parts_to_rational(decimal_coefficient, decimal_scale));
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(&integer),
                NumberRef::from(&decimal),
                NumericComparisonPolicy::Exact,
            ),
            Some(expected),
        );
    }

    /// Checks exact decimal comparisons against an independent `f64` rational oracle.
    #[cfg(feature = "big-decimal")]
    #[test]
    fn test_number_ref_comparison_exact_decimal_f64_oracle_property(
        coefficient in -1_000_000_i64..=1_000_000,
        scale in -32_i64..=32,
        sign in any::<bool>(),
        exponent in 0_u16..0x7ff,
        fraction in 0_u64..(1_u64 << 52),
    ) {
        let decimal = BigDecimal::new(BigInt::from(coefficient), scale);
        let float = finite_f64(sign, exponent, fraction);
        let expected = decimal_parts_to_rational(coefficient, scale)
            .cmp(&finite_f64_to_rational(float));
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(&decimal),
                NumberRef::from(float),
                NumericComparisonPolicy::Exact,
            ),
            Some(expected),
        );
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(float),
                NumberRef::from(&decimal),
                NumericComparisonPolicy::Exact,
            ),
            Some(expected.reverse()),
        );
    }

    /// Checks exact decimal comparisons against an independent `f32` rational oracle.
    #[cfg(feature = "big-decimal")]
    #[test]
    fn test_number_ref_comparison_exact_decimal_f32_oracle_property(
        coefficient in -1_000_000_i64..=1_000_000,
        scale in -32_i64..=32,
        sign in any::<bool>(),
        exponent in 0_u32..0xff,
        fraction in 0_u32..(1_u32 << 23),
    ) {
        let decimal = BigDecimal::new(BigInt::from(coefficient), scale);
        let float = f32::from_bits((u32::from(sign) << 31) | (exponent << 23) | fraction);
        let expected = decimal_parts_to_rational(coefficient, scale)
            .cmp(&finite_f64_to_rational(f64::from(float)));
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(&decimal),
                NumberRef::from(float),
                NumericComparisonPolicy::Exact,
            ),
            Some(expected),
        );
        prop_assert_eq!(
            compare_numbers(
                NumberRef::from(float),
                NumberRef::from(&decimal),
                NumericComparisonPolicy::Exact,
            ),
            Some(expected.reverse()),
        );
    }

    /// Checks two independent decimals and mixed representations against exact mathematics.
    #[cfg(feature = "big-decimal")]
    #[test]
    fn test_number_ref_exact_decimal_pair_oracle_and_transitivity(
        coefficient_a in -1_000_000_i64..=1_000_000,
        scale_a in -32_i64..=32,
        coefficient_b in -1_000_000_i64..=1_000_000,
        scale_b in -32_i64..=32,
        integer in any::<i128>(),
        sign in any::<bool>(),
        exponent in 0_u16..0x7ff,
        fraction in 0_u64..(1_u64 << 52),
    ) {
        let decimal_a = BigDecimal::new(BigInt::from(coefficient_a), scale_a);
        let decimal_b = BigDecimal::new(BigInt::from(coefficient_b), scale_b);
        let float = finite_f64(sign, exponent, fraction);
        let values = [
            NumberRef::from(&decimal_a),
            NumberRef::from(&decimal_b),
            NumberRef::from(integer),
            NumberRef::from(float),
        ];
        let expected = [
            decimal_parts_to_rational(coefficient_a, scale_a),
            decimal_parts_to_rational(coefficient_b, scale_b),
            BigRational::from_integer(BigInt::from(integer)),
            finite_f64_to_rational(float),
        ];
        for left in 0..values.len() {
            for middle in 0..values.len() {
                let left_middle = compare_numbers(
                    values[left],
                    values[middle],
                    NumericComparisonPolicy::Exact,
                );
                prop_assert_eq!(left_middle, Some(expected[left].cmp(&expected[middle])));
                for right in 0..values.len() {
                    let middle_right = compare_numbers(
                        values[middle],
                        values[right],
                        NumericComparisonPolicy::Exact,
                    );
                    if left_middle != Some(Ordering::Greater)
                        && middle_right != Some(Ordering::Greater)
                    {
                        prop_assert_ne!(
                            compare_numbers(
                                values[left],
                                values[right],
                                NumericComparisonPolicy::Exact,
                            ),
                            Some(Ordering::Greater),
                        );
                    }
                }
            }
        }
    }

    /// Checks every public non-NaN representation pair remains ordered.
    #[cfg(all(feature = "big-integer", feature = "big-decimal"))]
    #[test]
    fn test_number_ref_comparison_all_public_representations_are_ordered(
        signed in any::<i128>(),
        unsigned in any::<u128>(),
        float32_numerator in any::<i32>(),
        float64_sign in any::<bool>(),
        float64_exponent in 0_u16..0x7ff,
        float64_fraction in 0_u64..(1_u64 << 52),
        integer_coefficient in -1_000_000_i64..=1_000_000,
        decimal_coefficient in -1_000_000_i64..=1_000_000,
        decimal_scale in -32_i64..=32,
        second_decimal_coefficient in -1_000_000_i64..=1_000_000,
        second_decimal_scale in -32_i64..=32,
    ) {
        let float32 = float32_numerator as f32 / 17.0;
        let float64 = finite_f64(
            float64_sign,
            float64_exponent,
            float64_fraction,
        );
        let integer = BigInt::from(integer_coefficient);
        let decimal = BigDecimal::new(
            BigInt::from(decimal_coefficient),
            decimal_scale,
        );
        let second_decimal = BigDecimal::new(
            BigInt::from(second_decimal_coefficient),
            second_decimal_scale,
        );
        let values = [
            NumberRef::from(signed as i8),
            NumberRef::from(signed as i16),
            NumberRef::from(signed as i32),
            NumberRef::from(signed as i64),
            NumberRef::from(signed),
            NumberRef::from(unsigned as u8),
            NumberRef::from(unsigned as u16),
            NumberRef::from(unsigned as u32),
            NumberRef::from(unsigned as u64),
            NumberRef::from(unsigned),
            NumberRef::from(float32),
            NumberRef::from(float64),
            NumberRef::from(&integer),
            NumberRef::from(&decimal),
            NumberRef::from(&second_decimal),
        ];

        for policy in [
            NumericComparisonPolicy::Exact,
            NumericComparisonPolicy::Approximate,
        ] {
            for &left in &values {
                for &right in &values {
                    let forward = compare_numbers(left, right, policy);
                    let reverse = compare_numbers(right, left, policy);
                    prop_assert_ne!(forward, None);
                    prop_assert_eq!(reverse, forward.map(Ordering::reverse));
                }
            }
        }
    }
}

/// Checks equal decimal encodings and scale boundaries across mixed
/// representations.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_exact_decimal_pair_boundaries() {
    let negative_a = BigDecimal::new(BigInt::from(-1), 0);
    let negative_b = BigDecimal::new(BigInt::from(-100), 2);
    let zero_a = BigDecimal::new(BigInt::from(0), i64::MIN);
    let zero_b = BigDecimal::new(BigInt::from(0), i64::MAX);
    let one_a = BigDecimal::new(BigInt::from(1), 0);
    let one_b = BigDecimal::new(BigInt::from(100), 2);
    let tiny = [4097, 4096, 4095].map(|scale| BigDecimal::new(BigInt::from(1), scale));
    let huge = [-4095, -4096, -4097].map(|scale| BigDecimal::new(BigInt::from(1), scale));
    let groups: Vec<Vec<NumberRef<'_>>> = vec![
        vec![
            NumberRef::from(&negative_a),
            NumberRef::from(&negative_b),
            NumberRef::from(-1_i128),
            NumberRef::from(-1.0_f64),
        ],
        vec![
            NumberRef::from(&zero_a),
            NumberRef::from(&zero_b),
            NumberRef::from(0_i128),
            NumberRef::from(0.0_f64),
            NumberRef::from(-0.0_f64),
        ],
        vec![NumberRef::from(&tiny[0])],
        vec![NumberRef::from(&tiny[1])],
        vec![NumberRef::from(&tiny[2])],
        vec![
            NumberRef::from(&one_a),
            NumberRef::from(&one_b),
            NumberRef::from(1_i128),
            NumberRef::from(1.0_f64),
        ],
        vec![NumberRef::from(&huge[0])],
        vec![NumberRef::from(&huge[1])],
        vec![NumberRef::from(&huge[2])],
    ];
    for (left_index, left_group) in groups.iter().enumerate() {
        for (right_index, right_group) in groups.iter().enumerate() {
            for &left in left_group {
                for &right in right_group {
                    assert_exact(left, right, Some(left_index.cmp(&right_index)));
                }
            }
        }
    }
}

/// Checks borrowed BigDecimal comparisons at ordinary and large scales against
/// an independent exact-rational oracle in both operand directions.
#[cfg(all(feature = "big-decimal", feature = "big-integer"))]
#[test]
fn test_number_ref_mixed_big_decimal_large_coefficient_oracle_edges() {
    let large_integer = (BigInt::from(1_u8) << 4096_usize) + BigInt::from(123_u8);
    for scale in [0_i64, 1] {
        let decimal_coefficient = if scale == 0 {
            large_integer.clone()
        } else {
            &large_integer * BigInt::from(10_u8)
        };
        let decimal = BigDecimal::new(decimal_coefficient, scale);
        let exact_rational = decimal_to_rational(&decimal);
        let neighboring_decimal =
            BigDecimal::new(decimal.as_bigint_and_scale().0.into_owned() + BigInt::from(1_u8), scale);
        let candidates = [
            (
                NumberRef::from(&large_integer),
                BigRational::from_integer(large_integer.clone()),
            ),
            (
                NumberRef::from(i128::MAX),
                BigRational::from_integer(BigInt::from(i128::MAX)),
            ),
            (
                NumberRef::from(u128::MAX),
                BigRational::from_integer(BigInt::from(u128::MAX)),
            ),
            (NumberRef::from(f32::MAX), finite_f64_to_rational(f64::from(f32::MAX))),
            (NumberRef::from(f64::MAX), finite_f64_to_rational(f64::MAX)),
        ];
        for (other, other_rational) in candidates {
            let expected = exact_rational.cmp(&other_rational);
            assert_exact(NumberRef::from(&decimal), other, Some(expected));
        }
        assert_exact(
            NumberRef::from(&neighboring_decimal),
            NumberRef::from(&decimal),
            Some(Ordering::Greater),
        );
        assert_exact(
            NumberRef::from(&neighboring_decimal),
            NumberRef::from(&large_integer),
            Some(Ordering::Greater),
        );
    }

    for scale in [4096_i64, 4097] {
        let coefficient = BigInt::from(10_u8).pow(scale as u32);
        let decimal = BigDecimal::new(coefficient, scale);
        let neighbor = BigDecimal::new(BigInt::from(10_u8).pow(scale as u32) + BigInt::from(1_u8), scale);
        let expected = decimal_to_rational(&decimal);
        let one_integer = BigInt::from(1_u8);
        for (other, other_rational) in [
            (
                NumberRef::from(&one_integer),
                BigRational::from_integer(one_integer.clone()),
            ),
            (NumberRef::from(1_i128), BigRational::from_integer(BigInt::from(1_u8))),
            (NumberRef::from(1_u128), BigRational::from_integer(BigInt::from(1_u8))),
            (NumberRef::from(1.0_f32), finite_f64_to_rational(1.0)),
            (NumberRef::from(1.0_f64), finite_f64_to_rational(1.0)),
        ] {
            assert_exact(NumberRef::from(&decimal), other, Some(expected.cmp(&other_rational)));
        }
        assert_exact(
            NumberRef::from(&neighbor),
            NumberRef::from(&one_integer),
            Some(Ordering::Greater),
        );
    }
}

/// Covers decimal comparisons at zero, subnormal, and adjacent-float
/// boundaries.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_comparison_exact_decimal_float_oracle_edges() {
    for (coefficient, scale) in [(0_i64, 0_i64), (5, 1)] {
        let decimal = BigDecimal::new(BigInt::from(coefficient), scale);
        let expected_decimal = decimal_parts_to_rational(coefficient, scale);
        for float in [
            0.0_f64,
            -0.0,
            f64::from_bits(1),
            -f64::from_bits(1),
            f64::from_bits(0.5_f64.to_bits() - 1),
            0.5,
            f64::from_bits(0.5_f64.to_bits() + 1),
        ] {
            let expected = expected_decimal.cmp(&finite_f64_to_rational(float));
            assert_exact(NumberRef::from(&decimal), NumberRef::from(float), Some(expected));
        }
        for float in [
            0.0_f32,
            -0.0,
            f32::from_bits(1),
            -f32::from_bits(1),
            f32::from_bits(0.5_f32.to_bits() - 1),
            0.5,
            f32::from_bits(0.5_f32.to_bits() + 1),
        ] {
            let expected = expected_decimal.cmp(&finite_f64_to_rational(f64::from(float)));
            assert_exact(NumberRef::from(&decimal), NumberRef::from(float), Some(expected));
        }
    }
}

/// Keeps exact mixed decimal comparisons distinct from approximate float
/// comparison.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_comparison_decimal_sign_and_zero_fast_paths_preserve_semantics() {
    let tiny_positive = BigDecimal::new(BigInt::from(1_u8), 4097);
    let tiny_negative = -&tiny_positive;
    let positive_zero = NumberRef::from(0.0_f64);
    let negative_zero = NumberRef::from(-0.0_f32);

    assert_exact(NumberRef::from(&tiny_positive), positive_zero, Some(Ordering::Greater));
    assert_exact(NumberRef::from(&tiny_negative), positive_zero, Some(Ordering::Less));
    assert_exact(NumberRef::from(&tiny_positive), negative_zero, Some(Ordering::Greater));
    assert_exact(NumberRef::from(&tiny_negative), negative_zero, Some(Ordering::Less));
    assert_eq!(
        compare_numbers(
            NumberRef::from(&tiny_positive),
            positive_zero,
            NumericComparisonPolicy::Approximate
        ),
        Some(Ordering::Equal)
    );
    assert_eq!(
        compare_numbers(
            NumberRef::from(&tiny_negative),
            positive_zero,
            NumericComparisonPolicy::Approximate
        ),
        Some(Ordering::Equal)
    );
    assert_eq!(
        compare_numbers(
            NumberRef::from(&tiny_positive),
            NumberRef::from(-1.0_f64),
            NumericComparisonPolicy::Exact
        ),
        Some(Ordering::Greater)
    );
    assert_eq!(
        compare_numbers(
            NumberRef::from(&tiny_negative),
            NumberRef::from(1.0_f64),
            NumericComparisonPolicy::Exact
        ),
        Some(Ordering::Less)
    );
    assert_eq!(
        compare_numbers(
            NumberRef::from(&tiny_positive),
            NumberRef::from(f64::NAN),
            NumericComparisonPolicy::Exact
        ),
        None
    );
    assert_eq!(
        compare_numbers(
            NumberRef::from(&tiny_negative),
            NumberRef::from(f64::INFINITY),
            NumericComparisonPolicy::Exact
        ),
        Some(Ordering::Less)
    );
}

/// Keeps successful finite approximate projection distinct from exact
/// comparison.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_approximate_projection_remains_approximate() {
    let decimal = BigDecimal::from(9_007_199_254_740_993_i64);
    let float = 9_007_199_254_740_992_f64;
    let decimal_ref = NumberRef::from(&decimal);
    let float_ref = NumberRef::from(float);

    assert_eq!(
        compare_numbers(decimal_ref, float_ref, NumericComparisonPolicy::Exact),
        Some(Ordering::Greater)
    );
    assert_eq!(
        compare_numbers(float_ref, decimal_ref, NumericComparisonPolicy::Exact),
        Some(Ordering::Less)
    );
    assert_eq!(
        compare_numbers(decimal_ref, float_ref, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
    assert_eq!(
        compare_numbers(float_ref, decimal_ref, NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
}

/// Covers exact and approximate arbitrary-precision comparisons.
#[cfg(all(feature = "big-integer", feature = "big-decimal"))]
#[test]
fn test_number_ref_comparison_big_number_paths() {
    let integer = BigInt::from(u128::MAX) + BigInt::from(1_u8);
    assert_exact(
        NumberRef::from(&integer),
        NumberRef::from(u128::MAX),
        Some(Ordering::Greater),
    );

    let decimal = BigDecimal::from_str("0.1").expect("decimal fixture should parse");
    assert_eq!(
        compare_numbers(
            NumberRef::from(&decimal),
            NumberRef::from(0.1_f64),
            NumericComparisonPolicy::Exact,
        ),
        Some(Ordering::Less)
    );
    assert_eq!(
        compare_numbers(
            NumberRef::from(&decimal),
            NumberRef::from(0.1_f64),
            NumericComparisonPolicy::Approximate,
        ),
        Some(Ordering::Equal)
    );

    for value in [
        NumberRef::from(1_i8),
        NumberRef::from(1_i16),
        NumberRef::from(1_i32),
        NumberRef::from(1_i64),
        NumberRef::from(1_i128),
        NumberRef::from(1_u8),
        NumberRef::from(1_u16),
        NumberRef::from(1_u32),
        NumberRef::from(1_u64),
        NumberRef::from(1_u128),
        NumberRef::from(1.0_f32),
        NumberRef::from(1.0_f64),
    ] {
        assert_exact(NumberRef::from(&BigInt::from(1)), value, Some(Ordering::Equal));
    }

    assert_exact(
        NumberRef::from(&BigInt::from(0)),
        NumberRef::from(-f32::from_bits(1)),
        Some(Ordering::Greater),
    );
    for value in [NumberRef::from(f64::from_bits(1)), NumberRef::from(f64::MAX)] {
        assert_exact(NumberRef::from(&BigInt::from(0)), value, Some(Ordering::Less));
    }

    let negative_scale = BigDecimal::new(BigInt::from(12), -2);
    assert_exact(
        NumberRef::from(&negative_scale),
        NumberRef::from(&BigInt::from(1_200)),
        Some(Ordering::Equal),
    );

    let extreme_scale = BigDecimal::new(BigInt::from(0), i64::from(u32::MAX) + 1);
    let extreme_negative_scale = BigDecimal::new(BigInt::from(0), -(i64::from(u32::MAX) + 1));
    assert_exact(
        NumberRef::from(&extreme_negative_scale),
        NumberRef::from(&extreme_scale),
        Some(Ordering::Equal),
    );
    let large_scale = BigDecimal::new(BigInt::from(1), 1_000_000);
    let large_negative_scale = BigDecimal::new(BigInt::from(1), -1_000_000);
    assert_exact(
        NumberRef::from(&large_scale),
        NumberRef::from(&BigInt::from(0)),
        Some(Ordering::Greater),
    );
    assert_exact(
        NumberRef::from(&large_negative_scale),
        NumberRef::from(&BigInt::from(0)),
        Some(Ordering::Greater),
    );
    for value in [
        NumberRef::from(0_i8),
        NumberRef::from(0_i16),
        NumberRef::from(0_i32),
        NumberRef::from(0_i64),
        NumberRef::from(0_i128),
        NumberRef::from(0_u8),
        NumberRef::from(0_u16),
        NumberRef::from(0_u32),
        NumberRef::from(0_u64),
        NumberRef::from(0_u128),
        NumberRef::from(0.0_f32),
        NumberRef::from(0.0_f64),
    ] {
        assert_exact(NumberRef::from(&extreme_scale), value, Some(Ordering::Equal));
    }
    for value in [NumberRef::from(&integer), NumberRef::from(&decimal)] {
        assert_exact(NumberRef::from(&extreme_scale), value, Some(Ordering::Less));
    }

    let too_large_for_f64 = BigInt::from(1_u8) << 20_000;
    assert_eq!(
        compare_numbers(
            NumberRef::from(&too_large_for_f64),
            NumberRef::from(1.0_f64),
            NumericComparisonPolicy::Approximate,
        ),
        Some(Ordering::Greater)
    );
}

/// Covers direct BigInteger comparisons at fixed-width range boundaries.
#[cfg(feature = "big-integer")]
#[test]
fn test_number_ref_comparison_big_integer_fixed_boundaries() {
    let below_i128 = BigInt::from(i128::MIN) - BigInt::from(1_u8);
    let above_i128 = BigInt::from(i128::MAX) + BigInt::from(1_u8);
    let above_u128 = BigInt::from(u128::MAX) + BigInt::from(1_u8);

    assert_exact(
        NumberRef::from(&below_i128),
        NumberRef::from(i128::MIN),
        Some(Ordering::Less),
    );
    assert_exact(
        NumberRef::from(&above_i128),
        NumberRef::from(i128::MAX),
        Some(Ordering::Greater),
    );
    assert_exact(
        NumberRef::from(&above_u128),
        NumberRef::from(u128::MAX),
        Some(Ordering::Greater),
    );
    assert_exact(
        NumberRef::from(&BigInt::from(-1_i8)),
        NumberRef::from(0_u8),
        Some(Ordering::Less),
    );
}

/// Covers exact BigInteger/float ordering around the binary64 exponent limit.
#[cfg(feature = "big-integer")]
#[test]
fn test_number_ref_comparison_large_big_integer_floats() {
    for shift in [1023_u64, 1024, 4095, 65535] {
        let positive = BigInt::from(1_u8) << shift;
        let negative = -&positive;
        for (float, positive_ordering) in [
            (NumberRef::from(f32::MAX), Ordering::Greater),
            (
                NumberRef::from(f64::MAX),
                if shift == 1023 {
                    Ordering::Less
                } else {
                    Ordering::Greater
                },
            ),
            (NumberRef::from(1.0_f32), Ordering::Greater),
            (NumberRef::from(-1.0_f64), Ordering::Greater),
            (NumberRef::from(0.0_f32), Ordering::Greater),
            (NumberRef::from(-0.0_f64), Ordering::Greater),
        ] {
            assert_exact(NumberRef::from(&positive), float, Some(positive_ordering));
            assert_exact(NumberRef::from(&negative), float, Some(Ordering::Less));
        }

        let positive_ref = NumberRef::from(&positive);
        let negative_ref = NumberRef::from(&negative);
        assert_exact(positive_ref, NumberRef::from(f64::INFINITY), Some(Ordering::Less));
        assert_exact(
            positive_ref,
            NumberRef::from(f64::NEG_INFINITY),
            Some(Ordering::Greater),
        );
        assert_exact(negative_ref, NumberRef::from(f64::INFINITY), Some(Ordering::Less));
        assert_exact(
            negative_ref,
            NumberRef::from(f64::NEG_INFINITY),
            Some(Ordering::Greater),
        );
        assert_exact(positive_ref, NumberRef::from(f64::NAN), None);
        assert_exact(negative_ref, NumberRef::from(f64::NAN), None);
    }
}

/// Checks nearest-even projections for BigInteger and decimal scales.
#[cfg(all(feature = "big-integer", feature = "big-decimal"))]
#[test]
fn test_number_ref_approximate_big_integer_sticky_rounding_and_decimal_scales() {
    let base = BigInt::from(1_u8) << 128_usize;
    let midpoint = &base + (BigInt::from(1_u8) << 75_usize);
    let half_ulp = BigInt::from(1_u8) << 75_usize;
    let epsilon = BigInt::from(1_u8) << 63_usize;
    let cases = [
        (&midpoint - &epsilon, 0x47f0_0000_0000_0000_u64),
        (midpoint, 0x47f0_0000_0000_0000),
        (&base + half_ulp + epsilon, 0x47f0_0000_0000_0001),
    ];
    for (positive, expected_bits) in cases {
        let negative = -positive.clone();
        for (value, bits) in [(positive, expected_bits), (negative, expected_bits | (1_u64 << 63))] {
            let integer = NumberRef::from(&value);
            let expected = NumberRef::from(f64::from_bits(bits));
            assert_eq!(
                integer.compare(expected, NumericComparisonPolicy::Approximate),
                Some(Ordering::Equal),
                "integer {value}, expected f64 bits {bits:#018x}",
            );
            assert_eq!(
                expected.compare(integer, NumericComparisonPolicy::Approximate),
                Some(Ordering::Equal),
                "reversed comparison for integer {value}, expected f64 bits {bits:#018x}",
            );
        }
    }

    for scale in -5_i64..=0 {
        let decimal = BigDecimal::new(BigInt::from(1_234_567_u32), scale);
        let exact_integer = BigInt::from(1_234_567_u32) * BigInt::from(10_u8).pow(scale.unsigned_abs() as u32);
        let projected = exact_integer.to_f64().expect("fixture is finite");
        assert_eq!(
            NumberRef::from(&decimal).compare(NumberRef::from(projected), NumericComparisonPolicy::Approximate),
            Some(Ordering::Equal),
            "scale {scale}"
        );
    }
    let equivalent_scale_one = BigDecimal::new(BigInt::from(10_u8), 1);
    assert_eq!(
        NumberRef::from(&equivalent_scale_one).compare(NumberRef::from(1.0_f64), NumericComparisonPolicy::Approximate),
        Some(Ordering::Equal)
    );
}

/// Checks negative-scale decimal integers at, below, and above a binary64
/// midpoint.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_approximate_negative_scale_decimal_midpoint_rounding() {
    // 2^54 + 6 is 1,801,439,850,948,199 * 10. It is the exact midpoint
    // between 2^54 + 4 and 2^54 + 8; the upper endpoint has an even bit pattern.
    let midpoint_coefficient = BigInt::from(1_801_439_850_948_199_u64);
    let cases = [
        (&midpoint_coefficient - 1_u8, 0x434f_ffff_ffff_fffe_u64),
        (midpoint_coefficient.clone(), 0x4350_0000_0000_0002),
        (&midpoint_coefficient + 1_u8, 0x4350_0000_0000_0004),
    ];

    for (coefficient, expected_bits) in cases {
        let decimal = BigDecimal::new(coefficient.clone(), -1);
        let integer = NumberRef::from(&decimal);
        let expected = NumberRef::from(f64::from_bits(expected_bits));
        assert_eq!(
            integer.compare(expected, NumericComparisonPolicy::Approximate),
            Some(Ordering::Equal),
            "coefficient {coefficient}, expected bits {expected_bits:#018x}",
        );
        assert_eq!(
            expected.compare(integer, NumericComparisonPolicy::Approximate),
            Some(Ordering::Equal),
            "reversed comparison for coefficient {coefficient}, expected bits {expected_bits:#018x}",
        );
    }
}

/// Covers exact decimal comparisons on both sides of the materialization
/// threshold.
#[cfg(feature = "big-decimal")]
#[test]
fn test_number_ref_exact_scale_boundary_primitive() {
    for k in [4096_u32, 4097] {
        let power = BigInt::from(10_u8).pow(k);
        for (delta, expected) in [(-1_i32, Ordering::Less), (0, Ordering::Equal), (1, Ordering::Greater)] {
            let coefficient = &power + BigInt::from(delta);
            let positive = BigDecimal::new(coefficient.clone(), i64::from(k));
            let negative = BigDecimal::new(-coefficient, i64::from(k));
            for right in [NumberRef::from(1_i32), NumberRef::from(1_f64)] {
                assert_exact(NumberRef::from(&positive), right, Some(expected));
            }
            for right in [NumberRef::from(-1_i32), NumberRef::from(-1_f64)] {
                assert_exact(NumberRef::from(&negative), right, Some(expected.reverse()));
            }
        }
    }
}

/// Covers exact decimal and BigInteger comparisons across both scale branches.
#[cfg(all(feature = "big-integer", feature = "big-decimal"))]
#[test]
fn test_number_ref_exact_scale_boundary_big_integer() {
    for k in [4096_u32, 4097] {
        let power = BigInt::from(10_u8).pow(k);
        let one = BigInt::from(1_u8);
        for (delta, expected) in [(-1_i32, Ordering::Less), (0, Ordering::Equal), (1, Ordering::Greater)] {
            let coefficient = &power + BigInt::from(delta);
            let positive = BigDecimal::new(coefficient.clone(), i64::from(k));
            let negative = BigDecimal::new(-coefficient, i64::from(k));
            assert_exact(NumberRef::from(&positive), NumberRef::from(&one), Some(expected));
            let minus_one = -one.clone();
            assert_exact(
                NumberRef::from(&negative),
                NumberRef::from(&minus_one),
                Some(expected.reverse()),
            );

            let positive_integer_decimal = BigDecimal::new(one.clone(), -i64::from(k));
            let negative_integer_decimal = BigDecimal::new(-one.clone(), -i64::from(k));
            let neighbor = &power + BigInt::from(delta);
            let negative_neighbor = -neighbor.clone();
            assert_exact(
                NumberRef::from(&positive_integer_decimal),
                NumberRef::from(&neighbor),
                Some(expected.reverse()),
            );
            assert_exact(
                NumberRef::from(&negative_integer_decimal),
                NumberRef::from(&negative_neighbor),
                Some(expected),
            );
        }
    }
}
