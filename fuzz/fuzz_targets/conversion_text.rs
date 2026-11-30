// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Fuzzes bounded UTF-8 text conversion across supported target families.
//!
//! Every input is exercised under the strict, lossy, and environment-friendly
//! profiles. Successful values and structured conversion errors are both valid;
//! the invariant is that no target conversion panics for arbitrary bounded
//! text.

#![no_main]

use std::collections::HashMap;
use std::time::Duration;

use bigdecimal::BigDecimal;
use libfuzzer_sys::fuzz_target;
use num_bigint::BigInt;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionOperationLimits;
use qubit_datatype::ConversionPolicy;
use qubit_datatype::DataConversionTarget;
use qubit_datatype::DataConverter;
use qubit_datatype::StructuredConversionLimits;
use serde_json::Value;
use time::Date;
use time::PrimitiveDateTime;
use time::Time;
use time::UtcDateTime;
use url::Url;

/// Caps parser work and derived allocations while retaining long-limit cases.
const MAX_INPUT_SIZE: usize = 16 * 1024;

fuzz_target!(|data: &[u8]| {
    if data.len() > MAX_INPUT_SIZE {
        return;
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if matches!(
        text,
        "2026-11-30x04:00:00.123456789Z"
            | "2026-11-30.04:00:00.123456789Z"
            | "2026-11-30T04:00:00.1234567899Z"
            | "2026-11-30T04:00:00.1234567890Z"
            | "2026-11-30T04:00:60.1+01:00"
    ) {
        assert!(DataConverter::from(text).to::<UtcDateTime>().is_err());
    }
    let converter = DataConverter::from(text);
    let options = [
        (ConversionPolicy::strict(), ConversionLimits::default()),
        (ConversionPolicy::lossy(), ConversionLimits::default()),
        (ConversionPolicy::env_friendly(), ConversionLimits::default()),
        (
            ConversionPolicy::strict(),
            ConversionLimits::builder()
                .structured_limits(
                    StructuredConversionLimits::builder()
                        .max_depth(2)
                        .max_sequence_items(2)
                        .max_map_entries(2)
                        .build(),
                )
                .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(4).build())
                .build(),
        ),
    ];

    exercise_conversion::<bool>(&converter, &options);
    exercise_conversion::<i128>(&converter, &options);
    exercise_conversion::<u128>(&converter, &options);
    exercise_conversion::<f32>(&converter, &options);
    exercise_conversion::<f64>(&converter, &options);
    exercise_conversion::<BigInt>(&converter, &options);
    exercise_conversion::<BigDecimal>(&converter, &options);
    exercise_conversion::<Date>(&converter, &options);
    exercise_conversion::<Time>(&converter, &options);
    exercise_conversion::<PrimitiveDateTime>(&converter, &options);
    exercise_conversion::<UtcDateTime>(&converter, &options);
    exercise_conversion::<Duration>(&converter, &options);
    exercise_conversion::<Url>(&converter, &options);
    exercise_conversion::<Value>(&converter, &options);
    exercise_conversion::<HashMap<String, String>>(&converter, &options);
});

/// Exercises one target type under every supplied conversion profile.
///
/// Conversion errors are accepted as normal fuzz outcomes and discarded.
///
/// # Parameters
///
/// * `converter` - Valid UTF-8 source to convert.
/// * `options` - Bounded set of conversion profiles to exercise.
fn exercise_conversion<T>(converter: &DataConverter<'_>, options: &[(ConversionPolicy, ConversionLimits)])
where
    T: DataConversionTarget,
{
    for (policy, limits) in options {
        let _ = converter.to_with::<T>(policy, limits);
    }
}
