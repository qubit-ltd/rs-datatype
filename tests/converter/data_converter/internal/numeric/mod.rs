// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Tests mirroring internal numeric conversion responsibilities.

mod big_number_tests;
mod float_big_number_tests;
mod float_tests;
#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
mod float_text_oracle_tests;
mod float_text_tests;
mod integer_tests;
mod parsed_number_tests;
#[cfg(feature = "big-integer")]
mod sticky_rounding_tests;
mod syntax_tests;
