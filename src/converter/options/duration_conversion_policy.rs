// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! # Duration Conversion Policy
//!
//! Defines policy that controls duration conversion.

use serde::Deserialize;
use serde::Serialize;

use super::DurationRoundingPolicy;
use crate::duration::DurationUnit;
use crate::duration::DurationUnitParseMode;
use crate::duration::SuffixlessDurationPolicy;

mod duration_conversion_policy_builder;

pub use duration_conversion_policy_builder::DurationConversionPolicyBuilder;

/// Controls scalar conversions to and from [`std::time::Duration`].
///
/// Numeric input, suffixless string input, and output formatting use separate
/// policies so a protocol can assign different units to each direction.
/// Explicit unit suffixes in input strings always override the suffixless
/// string policy. [`Self::append_unit_suffix`] affects only string output.
/// Duration-to-String conversion rounds in the selected output unit when
/// [`DurationRoundingPolicy::HalfUp`] is selected. If that rounded unit count
/// would represent a value greater than [`std::time::Duration::MAX`], the
/// conversion returns `OutOfRange`. Duration-to-integer conversion instead
/// checks whether the rounded count fits the requested integer type.
///
/// This conversion behavior is separate from the Serde
/// `duration_millis_with_unit` adapter, whose serialization saturates at its
/// documented maximum millisecond value.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
///
/// use qubit_datatype::{
///     ConversionLimits,
///     ConversionPolicy,
///     DataConverter,
///     DurationConversionPolicy,
///     DurationRoundingPolicy,
///     DurationUnit,
///     SuffixlessDurationPolicy,
/// };
///
/// let duration = DurationConversionPolicy::builder()
///     .numeric_input_unit(DurationUnit::Seconds)
///     .suffixless_string_policy(SuffixlessDurationPolicy::Reject)
///     .output_unit(DurationUnit::Milliseconds)
///     .build();
/// let policy = ConversionPolicy::builder()
///     .duration_policy(duration)
///     .build();
/// let limits = ConversionLimits::default();
///
/// assert_eq!(
///     DataConverter::from(2_u64).to_with::<Duration>(&policy, &limits),
///     Ok(Duration::from_secs(2)),
/// );
/// assert_eq!(
///     DataConverter::from(Duration::from_secs(2)).to_with::<String>(&policy, &limits),
///     Ok("2000ms".to_owned()),
/// );
/// assert!(DataConverter::from("2").to_with::<Duration>(&policy, &limits).is_err());
///
/// // The lossy profile outputs milliseconds, but rounding Duration::MAX
/// // would produce a millisecond count that cannot be represented as a Duration.
/// assert!(DataConverter::from(Duration::MAX)
///     .to_with::<String>(&ConversionPolicy::lossy(), &limits)
///     .is_err());
///
/// // A value near the upper bound still round-trips when expressed exactly
/// // in nanoseconds, its selected output unit.
/// let near_max = Duration::new(u64::MAX, 999_000_000);
/// let nanos = ConversionPolicy::builder()
///     .duration_policy(
///         DurationConversionPolicy::builder()
///             .output_unit(DurationUnit::Nanoseconds)
///             .rounding_policy(DurationRoundingPolicy::HalfUp)
///             .build(),
///     )
///     .build();
/// let text = DataConverter::from(near_max).to_with::<String>(&nanos, &limits).unwrap();
/// assert_eq!(
///     DataConverter::from(text.as_str()).to_with::<Duration>(&nanos, &limits),
///     Ok(near_max),
/// );
/// ```
#[must_use]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DurationConversionPolicy {
    /// Unit assigned to integer sources converted to [`std::time::Duration`].
    numeric_input_unit: DurationUnit,
    /// Policy for Duration strings that omit an explicit unit suffix.
    suffixless_string_policy: SuffixlessDurationPolicy,
    /// Strictness applied to explicit Duration unit symbols.
    unit_parse_mode: DurationUnitParseMode,
    /// Unit used when converting a Duration to an integer or string.
    output_unit: DurationUnit,
    /// Whether formatted duration strings include the unit suffix.
    append_unit_suffix: bool,
    /// Policy for Duration output that has a remainder in the selected unit.
    rounding_policy: DurationRoundingPolicy,
}

impl DurationConversionPolicy {
    /// Creates a builder initialized with the default duration policy.
    #[inline]
    #[must_use]
    pub fn builder() -> DurationConversionPolicyBuilder {
        DurationConversionPolicyBuilder::new()
    }

    /// Converts this policy into a builder for explicit customization.
    #[inline]
    #[must_use]
    pub fn into_builder(self) -> DurationConversionPolicyBuilder {
        DurationConversionPolicyBuilder { policy: self }
    }

    /// Creates duration options for environment-variable input.
    ///
    /// The profile interprets suffixless integers as milliseconds and accepts
    /// Lenient-only unit aliases. Numeric input and output retain the default
    /// millisecond representation.
    ///
    /// # Returns
    ///
    /// Environment-friendly duration conversion policy.
    #[inline]
    pub fn env_friendly() -> Self {
        Self::default()
            .with_suffixless_string_policy(SuffixlessDurationPolicy::Assume(DurationUnit::Milliseconds))
            .with_unit_parse_mode(DurationUnitParseMode::Lenient)
    }

    /// Returns the unit assigned to integer sources.
    ///
    /// # Returns
    ///
    /// The unit used to interpret integer sources.
    #[inline]
    pub const fn numeric_input_unit(&self) -> DurationUnit {
        self.numeric_input_unit
    }

    /// Returns the policy for Duration text without an explicit suffix.
    ///
    /// # Returns
    ///
    /// The configured suffixless-input policy.
    #[inline]
    pub const fn suffixless_string_policy(&self) -> SuffixlessDurationPolicy {
        self.suffixless_string_policy
    }

    /// Returns the strictness applied to explicit Duration unit symbols.
    ///
    /// # Returns
    ///
    /// The configured strict or lenient unit parse mode.
    #[inline]
    pub const fn unit_parse_mode(&self) -> DurationUnitParseMode {
        self.unit_parse_mode
    }

    /// Returns the unit used for Duration output.
    ///
    /// # Returns
    ///
    /// The unit used for integer and string output.
    #[inline]
    pub const fn output_unit(&self) -> DurationUnit {
        self.output_unit
    }

    /// Returns whether formatted Duration text includes a unit suffix.
    ///
    /// # Returns
    ///
    /// `true` when formatted strings append the selected unit symbol.
    ///
    /// ```compile_fail
    /// #![deny(unused_must_use)]
    /// use qubit_datatype::DurationConversionPolicy;
    ///
    /// DurationConversionPolicy::default().append_unit_suffix();
    /// ```
    #[must_use]
    #[inline]
    pub const fn append_unit_suffix(&self) -> bool {
        self.append_unit_suffix
    }

    /// Returns the Duration output rounding policy.
    ///
    /// # Returns
    ///
    /// The policy applied when output units have a remainder.
    #[inline]
    pub const fn rounding_policy(&self) -> DurationRoundingPolicy {
        self.rounding_policy
    }

    /// Returns a copy with a different numeric input unit.
    ///
    /// # Parameters
    ///
    /// * `unit` - Unit assigned to integer sources converted to a Duration.
    ///
    /// # Returns
    ///
    /// Updated options.
    #[inline]
    pub(crate) fn with_numeric_input_unit(mut self, unit: DurationUnit) -> Self {
        self.numeric_input_unit = unit;
        self
    }

    /// Returns a copy with a different suffixless string policy.
    ///
    /// # Parameters
    ///
    /// * `policy` - Rule for Duration strings without a unit suffix.
    ///
    /// # Returns
    ///
    /// Updated options.
    #[inline]
    pub(crate) fn with_suffixless_string_policy(mut self, policy: SuffixlessDurationPolicy) -> Self {
        self.suffixless_string_policy = policy;
        self
    }

    /// Returns a copy with a different Duration unit parse mode.
    ///
    /// # Parameters
    ///
    /// * `unit_parse_mode` - New explicit-unit parse mode.
    ///
    /// # Returns
    ///
    /// Updated options.
    #[inline]
    pub(crate) const fn with_unit_parse_mode(mut self, unit_parse_mode: DurationUnitParseMode) -> Self {
        self.unit_parse_mode = unit_parse_mode;
        self
    }

    /// Returns a copy with a different Duration output unit.
    ///
    /// # Parameters
    ///
    /// * `unit` - Unit used for Duration-to-integer and Duration-to-string
    ///   conversions.
    ///
    /// # Returns
    ///
    /// Updated options.
    #[inline]
    pub(crate) fn with_output_unit(mut self, unit: DurationUnit) -> Self {
        self.output_unit = unit;
        self
    }

    /// Returns a copy with suffix formatting enabled or disabled.
    ///
    /// # Parameters
    ///
    /// * `append_unit_suffix` - Whether formatted strings include the unit
    ///   suffix.
    ///
    /// # Returns
    ///
    /// Updated options.
    #[inline]
    pub(crate) fn with_append_unit_suffix(mut self, append_unit_suffix: bool) -> Self {
        self.append_unit_suffix = append_unit_suffix;
        self
    }

    /// Returns a copy with a different Duration output rounding policy.
    ///
    /// # Parameters
    ///
    /// * `rounding_policy` - New output rounding policy.
    ///
    /// # Returns
    ///
    /// Updated options.
    #[inline]
    pub(crate) const fn with_rounding_policy(mut self, rounding_policy: DurationRoundingPolicy) -> Self {
        self.rounding_policy = rounding_policy;
        self
    }
}

impl Default for DurationConversionPolicy {
    /// Creates default duration conversion policy.
    ///
    /// # Returns
    ///
    /// Strict millisecond-based Duration conversion options.
    #[inline]
    fn default() -> Self {
        Self {
            numeric_input_unit: DurationUnit::default(),
            suffixless_string_policy: SuffixlessDurationPolicy::Reject,
            unit_parse_mode: DurationUnitParseMode::Strict,
            output_unit: DurationUnit::default(),
            append_unit_suffix: true,
            rounding_policy: DurationRoundingPolicy::default(),
        }
    }
}
