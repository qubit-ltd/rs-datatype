// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! # Data List Conversion Error
//!
//! Defines errors returned by reusable batch data conversions.

use super::data_conversion_error::DataConversionError;

/// Reports the first failure in an ordered batch conversion.
///
/// For an item failure, [`Self::source_index`] is its original zero-based
/// index before collection filtering. A scalar batch rejected during
/// whole-source admission reports index 0 before any item is scanned.
/// [`Self::conversion_error`] returns the complete single-value conversion
/// error, which is also exposed as the standard error source.
///
/// # Examples
///
/// ```
/// use qubit_datatype::{DataConversionError, DataListConversionError, DataType};
///
/// let cause = DataConversionError::missing(DataType::String, DataType::Bool);
/// let error = DataListConversionError::new(2, cause);
/// assert_eq!(error.source_index(), 2);
/// assert_eq!(error.conversion_error().kind(), qubit_datatype::DataConversionErrorKind::Missing);
/// ```
#[must_use]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Data conversion failed at source index {source_index}: {source}")]
pub struct DataListConversionError {
    /// Original zero-based item index before collection filtering, or 0 when
    /// scalar whole-source admission rejects the batch before scanning items.
    source_index: usize,
    /// Original single-value conversion error.
    #[source]
    source: DataConversionError,
}

impl DataListConversionError {
    /// Creates an error for a failed item or scalar whole-source admission in
    /// an ordered batch conversion.
    ///
    /// # Parameters
    ///
    /// * `source_index` - Original zero-based item position before collection
    ///   filtering, or 0 for a scalar whole-source admission rejection.
    /// * `source` - Single-value conversion error produced for the failed item
    ///   or whole-source admission.
    ///
    /// # Returns
    ///
    /// A list conversion error containing the source index and cause.
    #[inline]
    pub const fn new(source_index: usize, source: DataConversionError) -> Self {
        Self { source_index, source }
    }

    /// Returns the index associated with the batch conversion failure.
    ///
    /// # Returns
    ///
    /// For an item failure, its original zero-based position before collection
    /// filtering. A scalar whole-source admission rejection returns 0 before
    /// any item is scanned.
    #[must_use]
    #[inline]
    pub const fn source_index(&self) -> usize {
        self.source_index
    }

    /// Returns the single-value conversion error produced for the failed item.
    ///
    /// # Returns
    ///
    /// A shared reference to the underlying conversion error.
    ///
    /// ```compile_fail
    /// #![deny(unused_must_use)]
    /// use qubit_datatype::{
    ///     DataConversionError,
    ///     DataListConversionError,
    ///     DataType,
    /// };
    ///
    /// let error = DataListConversionError::new(
    ///     0,
    ///     DataConversionError::missing(DataType::String, DataType::Bool),
    /// );
    /// error.conversion_error();
    /// ```
    #[must_use = "the conversion error should be inspected"]
    #[inline]
    pub const fn conversion_error(&self) -> &DataConversionError {
        &self.source
    }

    /// Consumes this error and returns its single-value conversion error.
    ///
    /// # Returns
    ///
    /// The owned underlying conversion error.
    #[inline]
    pub fn into_conversion_error(self) -> DataConversionError {
        self.source
    }

    /// Consumes this error and returns its source index and conversion error.
    ///
    /// # Returns
    ///
    /// The source index and owned conversion error. For an item failure, the
    /// index is its original zero-based position before collection filtering;
    /// a scalar whole-source admission rejection uses index 0 before scanning.
    #[must_use = "the source index and conversion error should be inspected"]
    #[inline]
    pub fn into_parts(self) -> (usize, DataConversionError) {
        (self.source_index, self.source)
    }
}
