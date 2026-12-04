// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! # Data Conversion Error
//!
//! Defines errors returned by reusable data conversions.

use qubit_budget::BudgetError;
use qubit_budget::MeasuredBudgetError;
use qubit_budget::Observation;
use qubit_budget::QuantityConversionError;

use super::super::conversion_resource::ConversionResource;
use super::data_conversion_error_kind::DataConversionErrorKind;
use super::internal::DataConversionErrorInner;
use super::invalid_value_reason::InvalidValueReason;
use super::json_conversion_diagnostic::JsonConversionDiagnostic;
use crate::datatype::DataType;

/// Describes why a source value could not be converted.
///
/// The error exposes stable classification and context through accessors while
/// keeping its variant representation private. Resource failures expose their
/// underlying cause through the standard [`std::error::Error`] chain, while
/// stable accessors remain the recommended way to classify conversion errors.
/// Source values are deliberately not retained or formatted, which makes
/// these errors safe to surface for secrets such as environment variables.
///
/// # Examples
///
/// ```
/// use qubit_datatype::{
///     DataConversionErrorKind, DataConverter, InvalidValueReason,
/// };
///
/// let error = DataConverter::from("not-a-number").to::<u32>().unwrap_err();
/// assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
/// assert!(matches!(
///     error.reason(),
///     Some(InvalidValueReason::InvalidSyntax { .. }),
/// ));
/// ```
#[must_use]
#[derive(Debug, Clone, Eq, thiserror::Error)]
#[error(transparent)]
pub struct DataConversionError {
    /// Variant-specific conversion error details.
    inner: DataConversionErrorInner,
}

/// Compares conversion errors by their stable public error context.
///
/// JSON diagnostic location metadata is intentionally excluded from equality,
/// so equivalent invalid-value failures compare equal regardless of decoder
/// location details.
impl PartialEq for DataConversionError {
    /// Compares the error kind and its stable conversion details.
    ///
    /// JSON diagnostic metadata is ignored for invalid-value errors.
    ///
    /// # Parameters
    ///
    /// * `self` - Error whose stable conversion details are compared.
    /// * `other` - Error compared with `self`.
    fn eq(&self, other: &Self) -> bool {
        match (&self.inner, &other.inner) {
            (
                DataConversionErrorInner::InvalidValue {
                    from: left_from,
                    to: left_to,
                    reason: left_reason,
                    ..
                },
                DataConversionErrorInner::InvalidValue {
                    from: right_from,
                    to: right_to,
                    reason: right_reason,
                    ..
                },
            ) => left_from == right_from && left_to == right_to && left_reason == right_reason,
            _ => self.inner == other.inner,
        }
    }
}

impl DataConversionError {
    /// Creates an error for a missing source value.
    ///
    /// # Parameters
    ///
    /// * `from` - Declared source data type.
    /// * `to` - Requested target data type.
    ///
    /// # Returns
    ///
    /// A missing-value conversion error.
    #[inline]
    pub const fn missing(from: DataType, to: DataType) -> Self {
        Self {
            inner: DataConversionErrorInner::Missing { from, to },
        }
    }

    /// Creates an error for a first-value conversion from an empty collection.
    ///
    /// # Parameters
    ///
    /// * `to` - Requested target data type.
    ///
    /// # Returns
    ///
    /// An empty-collection conversion error.
    #[inline]
    pub const fn empty_collection(to: DataType) -> Self {
        Self {
            inner: DataConversionErrorInner::EmptyCollection { to },
        }
    }

    /// Creates an error for an unsupported source and target type pair.
    ///
    /// # Parameters
    ///
    /// * `from` - Declared source data type.
    /// * `to` - Requested target data type.
    ///
    /// # Returns
    ///
    /// An unsupported-conversion error.
    #[inline]
    pub const fn unsupported(from: DataType, to: DataType) -> Self {
        Self {
            inner: DataConversionErrorInner::Unsupported { from, to },
        }
    }

    /// Creates an error for an invalid value in a supported conversion.
    ///
    /// # Parameters
    ///
    /// * `from` - Declared source data type.
    /// * `to` - Requested target data type.
    /// * `reason` - Stable, value-free rejection reason.
    ///
    /// # Returns
    ///
    /// An invalid-value conversion error.
    #[inline]
    pub const fn invalid(from: DataType, to: DataType, reason: InvalidValueReason) -> Self {
        Self {
            inner: DataConversionErrorInner::InvalidValue {
                from,
                to,
                reason,
                json_diagnostic: None,
            },
        }
    }

    /// Creates an error for a conversion resource limit violation.
    ///
    /// # Parameters
    ///
    /// * `from` - Declared source data type.
    /// * `to` - Requested target data type.
    /// * `source` - Complete point or cumulative budget failure.
    ///
    /// # Returns
    ///
    /// A resource-limit conversion error.
    #[inline]
    pub(crate) fn limit_exceeded(from: DataType, to: DataType, source: BudgetError<ConversionResource, u64>) -> Self {
        Self {
            inner: DataConversionErrorInner::LimitExceeded { from, to, source },
        }
    }

    /// Creates an error for an unrepresentable native resource measurement.
    ///
    /// # Parameters
    ///
    /// * `from` - Declared source data type.
    /// * `to` - Requested target data type.
    /// * `resource` - Resource whose measurement could not fit the quantity.
    /// * `source` - Exact native quantity conversion failure.
    ///
    /// # Returns
    ///
    /// A conversion measurement error distinct from a budget-limit violation.
    #[inline]
    pub(crate) fn quantity(
        from: DataType,
        to: DataType,
        resource: ConversionResource,
        source: QuantityConversionError,
    ) -> Self {
        Self {
            inner: DataConversionErrorInner::Quantity {
                from,
                to,
                resource,
                source,
            },
        }
    }

    /// Maps native measurement accounting into a public conversion error.
    ///
    /// # Parameters
    ///
    /// * `from` - Declared source data type.
    /// * `to` - Requested target data type.
    /// * `error` - Budget or native quantity measurement failure.
    ///
    /// # Returns
    ///
    /// The corresponding resource-limit or quantity conversion error.
    #[inline]
    pub(crate) fn measured_limit(
        from: DataType,
        to: DataType,
        error: MeasuredBudgetError<ConversionResource, u64>,
    ) -> Self {
        match error {
            MeasuredBudgetError::Budget(error) => Self::limit_exceeded(from, to, error),
            MeasuredBudgetError::Quantity { resource, source } => Self::quantity(from, to, resource, source),
        }
    }

    /// Returns the stable classification of this error.
    ///
    /// # Returns
    ///
    /// The conversion error kind.
    #[inline]
    pub const fn kind(&self) -> DataConversionErrorKind {
        match &self.inner {
            DataConversionErrorInner::Missing { .. } => DataConversionErrorKind::Missing,
            DataConversionErrorInner::EmptyCollection { .. } => DataConversionErrorKind::EmptyCollection,
            DataConversionErrorInner::Unsupported { .. } => DataConversionErrorKind::Unsupported,
            DataConversionErrorInner::InvalidValue { .. } => DataConversionErrorKind::InvalidValue,
            DataConversionErrorInner::LimitExceeded { .. } => DataConversionErrorKind::LimitExceeded,
            DataConversionErrorInner::Quantity { .. } => DataConversionErrorKind::Quantity,
        }
    }

    /// Reports whether this error represents a missing source value.
    ///
    /// # Returns
    ///
    /// `true` only for a missing-value error; otherwise, `false`.
    ///
    /// ```compile_fail
    /// #![deny(unused_must_use)]
    /// use qubit_datatype::{DataConversionError, DataType};
    ///
    /// let error = DataConversionError::missing(DataType::String, DataType::Bool);
    /// error.is_missing();
    /// ```
    #[must_use]
    #[inline]
    pub const fn is_missing(&self) -> bool {
        matches!(&self.inner, DataConversionErrorInner::Missing { .. })
    }

    /// Returns the declared source data type when one exists.
    ///
    /// # Returns
    ///
    /// `Some` with the source type for value-based errors, or `None` for an
    /// empty-collection error because no source value exists.
    #[inline]
    pub const fn from_type(&self) -> Option<DataType> {
        match &self.inner {
            DataConversionErrorInner::Missing { from, .. }
            | DataConversionErrorInner::Unsupported { from, .. }
            | DataConversionErrorInner::InvalidValue { from, .. }
            | DataConversionErrorInner::LimitExceeded { from, .. }
            | DataConversionErrorInner::Quantity { from, .. } => Some(*from),
            DataConversionErrorInner::EmptyCollection { .. } => None,
        }
    }

    /// Returns the requested target data type.
    ///
    /// # Returns
    ///
    /// The target type recorded by this error.
    #[inline]
    pub const fn to_type(&self) -> DataType {
        match &self.inner {
            DataConversionErrorInner::Missing { to, .. }
            | DataConversionErrorInner::Unsupported { to, .. }
            | DataConversionErrorInner::InvalidValue { to, .. }
            | DataConversionErrorInner::LimitExceeded { to, .. }
            | DataConversionErrorInner::Quantity { to, .. }
            | DataConversionErrorInner::EmptyCollection { to } => *to,
        }
    }

    /// Returns the invalid-value reason when one exists.
    ///
    /// # Returns
    ///
    /// `Some` with the rejection reason for an invalid-value error, or `None`
    /// for all other error kinds.
    #[inline]
    pub const fn reason(&self) -> Option<&InvalidValueReason> {
        match &self.inner {
            DataConversionErrorInner::InvalidValue { reason, .. } => Some(reason),
            _ => None,
        }
    }

    /// Returns safe JSON decoder metadata, when this is a JSON decoding error.
    ///
    /// This diagnostic contains only a stable category and optional location;
    /// it does not retain source text and does not affect error equality.
    /// `InvalidJson` and `NumberOutOfRange` columns count Unicode characters;
    /// `Deserialize` columns count UTF-8 bytes. JSON serialization failures
    /// and budget failures have no diagnostic.
    ///
    /// Returns `None` for non-JSON failures and JSON budget failures.
    ///
    /// # Examples
    ///
    /// ```
    /// use qubit_datatype::{DataConverter, JsonConversionErrorCategory};
    ///
    /// #[cfg(feature = "json")]
    /// {
    ///     let error = DataConverter::from("{\n@}")
    ///         .to::<serde_json::Value>()
    ///         .expect_err("invalid JSON");
    ///     let diagnostic = error.json_diagnostic().expect("JSON diagnostic");
    ///     assert_eq!(diagnostic.category(), JsonConversionErrorCategory::InvalidJson);
    ///     assert_eq!(diagnostic.line(), Some(2));
    ///     assert_eq!(diagnostic.column(), Some(1));
    /// }
    /// ```
    #[inline]
    pub const fn json_diagnostic(&self) -> Option<&JsonConversionDiagnostic> {
        match &self.inner {
            DataConversionErrorInner::InvalidValue { json_diagnostic, .. } => json_diagnostic.as_ref(),
            _ => None,
        }
    }

    /// Returns the conversion resource associated with an accounting failure.
    ///
    /// # Returns
    ///
    /// `Some` for resource-limit and native-measurement failures, or `None`
    /// for conversion errors unrelated to resource accounting.
    #[inline]
    pub const fn resource(&self) -> Option<ConversionResource> {
        match &self.inner {
            DataConversionErrorInner::LimitExceeded { source, .. } => Some(*source.resource()),
            DataConversionErrorInner::Quantity { resource, .. } => Some(*resource),
            _ => None,
        }
    }

    /// Returns the configured limit associated with a resource-limit failure.
    ///
    /// # Returns
    ///
    /// `Some` with the point maximum or cumulative limit for a
    /// resource-limit error, or `None` for every other error kind.
    #[inline]
    pub const fn configured_limit(&self) -> Option<u64> {
        match &self.inner {
            DataConversionErrorInner::LimitExceeded { source, .. } => Some(source.configured_limit()),
            _ => None,
        }
    }

    /// Returns the safe lower bound observed by a failed point-limit check.
    ///
    /// # Returns
    ///
    /// `Some` for a point-limit failure, including inexact observations, or
    /// `None` for cumulative and non-budget failures.
    #[inline]
    pub const fn observed_lower_bound(&self) -> Option<u64> {
        match &self.inner {
            DataConversionErrorInner::LimitExceeded { source, .. } => source.observed_lower_bound(),
            _ => None,
        }
    }

    /// Reports whether a point-limit observation is exact.
    ///
    /// # Returns
    ///
    /// `Some(true)` for an exact point observation, `Some(false)` for a
    /// lower-bound observation, or `None` when the error is not a point-limit
    /// failure.
    #[inline]
    pub const fn observation_is_exact(&self) -> Option<bool> {
        match &self.inner {
            DataConversionErrorInner::LimitExceeded { source, .. } => match source.observation() {
                Some(Observation::Exact(_)) => Some(true),
                Some(Observation::AtLeast(_)) => Some(false),
                None => None,
            },
            _ => None,
        }
    }

    /// Returns cumulative usage before a failed request.
    ///
    /// # Returns
    ///
    /// `Some` for an insufficient cumulative budget, or `None` for point-limit
    /// and non-budget failures.
    #[inline]
    pub fn used(&self) -> Option<u64> {
        match &self.inner {
            DataConversionErrorInner::LimitExceeded { source, .. } => source.used(),
            _ => None,
        }
    }

    /// Returns capacity remaining before a failed cumulative request.
    ///
    /// # Returns
    ///
    /// `Some` for an insufficient cumulative budget, or `None` for point-limit
    /// and non-budget failures.
    #[inline]
    pub const fn remaining(&self) -> Option<u64> {
        match &self.inner {
            DataConversionErrorInner::LimitExceeded { source, .. } => source.remaining(),
            _ => None,
        }
    }

    /// Returns the rejected quantity reported by a failed cumulative request.
    ///
    /// # Returns
    ///
    /// `Some` for an insufficient cumulative budget, or `None` for point-limit
    /// and non-budget failures. This is the rejected cumulative request amount:
    /// an early preflight check may report a conservative minimum, while a
    /// chunked formatter may report one write at a time. It is not necessarily
    /// the exact length of the complete output text.
    #[inline]
    pub const fn requested(&self) -> Option<u64> {
        match &self.inner {
            DataConversionErrorInner::LimitExceeded { source, .. } => source.requested(),
            _ => None,
        }
    }

    /// Returns the resource whose native measurement could not fit `u64`.
    ///
    /// # Returns
    ///
    /// `Some` with the resource for a native-measurement failure, or `None`
    /// for every other error kind.
    #[inline]
    pub const fn quantity_resource(&self) -> Option<ConversionResource> {
        match &self.inner {
            DataConversionErrorInner::Quantity { resource, .. } => Some(*resource),
            _ => None,
        }
    }

    /// Attaches value-free JSON decoder metadata to an invalid-value error.
    ///
    /// # Parameters
    ///
    /// * `diagnostic` - Stable error category and optional source location; it
    ///   contains no source text.
    ///
    /// # Returns
    ///
    /// The same error with `diagnostic` attached when it is an invalid-value
    /// error. Other error kinds are returned unchanged.
    #[cfg(feature = "json")]
    #[inline]
    pub(crate) fn with_json_diagnostic(mut self, diagnostic: JsonConversionDiagnostic) -> Self {
        if let DataConversionErrorInner::InvalidValue { json_diagnostic, .. } = &mut self.inner {
            *json_diagnostic = Some(diagnostic);
        }
        self
    }
}
