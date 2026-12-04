// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Policy-driven comparison across numeric representations.

mod internal;
mod number_ref;
mod numeric_comparison_policy;

#[cfg(all(feature = "converter", feature = "big-integer"))]
pub(crate) use internal::bigint_to_f64_nearest_even;
#[cfg(all(feature = "big-decimal", feature = "converter"))]
pub(crate) use internal::decimal_float_text;
pub use number_ref::NumberRef;
pub use numeric_comparison_policy::NumericComparisonPolicy;
