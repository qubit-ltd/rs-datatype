// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Policy for rounding Duration output units.

use serde::Deserialize;
use serde::Serialize;

/// Controls Duration conversion when the selected output unit has a remainder.
/// For Duration-to-String conversion, the rounded unit count must still
/// represent a value no greater than [`std::time::Duration::MAX`]; otherwise
/// conversion returns `OutOfRange`. Duration-to-integer conversion separately
/// checks the requested integer type's representable range. This differs from
/// the Serde `duration_millis_with_unit` adapter, which saturates during
/// serialization.
///
/// This enum intentionally defines a closed policy set. Exhaustive matching is
/// part of its API contract; adding a variant is a deliberate breaking change.
///
/// # Examples
///
/// ```
/// use qubit_datatype::DurationRoundingPolicy;
///
/// assert_eq!(DurationRoundingPolicy::default(), DurationRoundingPolicy::Reject);
/// ```
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DurationRoundingPolicy {
    /// Reject a Duration that is not an exact multiple of the output unit.
    #[default]
    Reject,
    /// Round to the nearest output unit, with exact halves rounded upward.
    ///
    /// For Duration-to-String conversion, an unrepresentable rounded value
    /// returns `OutOfRange` rather than being saturated.
    HalfUp,
}
