// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! # Scalar String Data Conversion
//!
//! Provides conversion of a single scalar string into collection values.

use super::conversion_session::ConversionSession;
use super::data_conversion_target::DataConversionTarget;
use super::error::DataConversionError;
use super::error::DataListConversionError;
use super::options::ConversionLimits;
use super::options::ConversionPolicy;

/// Converts a scalar string as a configurable collection source.
///
/// This type applies [`ConversionPolicy::collection`] when converting a
/// scalar string to a vector or first value. It keeps scalar strings such as
/// `"1,2,3"` distinct from already-materialized string collections such as
/// `["1", "2", "3"]`.
///
/// # Type Parameters
///
/// * `'a` - Lifetime of the borrowed scalar string source.
///
/// # Examples
///
/// ```
/// use qubit_datatype::CollectionConversionPolicy;
/// use qubit_datatype::ConversionLimits;
/// use qubit_datatype::ConversionPolicy;
/// use qubit_datatype::ScalarStringDataConverters;
///
/// let collection = CollectionConversionPolicy::builder()
///     .split_scalar_strings(true)
///     .delimiters([','])
///     .build();
/// let policy = ConversionPolicy::builder().collection_policy(collection).build();
/// let limits = ConversionLimits::default();
/// let values = ScalarStringDataConverters::from("1,2,3")
///     .to_vec_with::<u32>(&policy, &limits)
///     .unwrap();
/// assert_eq!(values, vec![1, 2, 3]);
/// ```
#[must_use]
#[derive(Debug, Clone, Copy)]
pub struct ScalarStringDataConverters<'a> {
    /// The scalar string source.
    source: &'a str,
}

impl<'a> ScalarStringDataConverters<'a> {
    /// Creates a scalar string converter.
    ///
    /// # Parameters
    ///
    /// * `source` - Scalar string source.
    ///
    /// # Returns
    ///
    /// Returns a converter that can split the scalar source when requested by
    /// collection options.
    #[inline]
    pub const fn new(source: &'a str) -> Self {
        Self { source }
    }

    /// Converts the scalar string to a vector using default options.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target element type.
    ///
    /// # Returns
    ///
    /// Returns converted values.
    ///
    /// # Errors
    ///
    /// Returns [`DataListConversionError`] when the scalar string cannot be
    /// normalized, split, or converted to the requested element type.
    #[inline]
    pub fn to_vec<T>(self) -> Result<Vec<T>, DataListConversionError>
    where
        T: DataConversionTarget,
    {
        self.to_vec_with(ConversionPolicy::default_ref(), ConversionLimits::default_ref())
    }

    /// Converts the scalar string to a vector using the specified policy and
    /// limits.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target element type.
    ///
    /// # Parameters
    ///
    /// * `policy` - Semantic conversion policy used for scalar string
    ///   normalization, splitting, and item conversion.
    /// * `limits` - Value-level and operation-level resource limits.
    ///
    /// # Returns
    ///
    /// Returns converted values.
    ///
    /// # Errors
    ///
    /// Returns [`DataListConversionError`] when the scalar string cannot be
    /// normalized, split, or converted to the requested element type.
    pub fn to_vec_with<'b, T>(
        self,
        policy: &'b ConversionPolicy,
        limits: &'b ConversionLimits,
    ) -> Result<Vec<T>, DataListConversionError>
    where
        'a: 'b,
        T: DataConversionTarget,
    {
        let mut session = ConversionSession::new(policy, limits);
        self.to_vec_in(&mut session)
    }

    /// Converts the scalar string using an existing conversion session.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target element type.
    ///
    /// # Parameters
    ///
    /// * `session` - Session reused for source admission and item conversion.
    ///
    /// # Returns
    ///
    /// Returns converted values in retained source order.
    ///
    /// # Errors
    ///
    /// Returns [`DataListConversionError`] at the first source admission,
    /// splitting, or item conversion error and stops processing. On failure,
    /// the successfully converted prefix is dropped, while entry, input,
    /// output, and structured charges already committed to `session` remain
    /// in effect. If the first item converts and the next item's output
    /// exceeds its limit, the first item's output remains charged even though
    /// the prefix is dropped. Accounting staged by the failed sub-operation
    /// is rolled back. The source text is charged once before splitting;
    /// source admission failures retain the index and accounting behavior of
    /// the underlying source admission. A whole-source admission rejection
    /// is reported at index 0 before scanning or charging any entries. Later
    /// split or conversion failures use the original zero-based entry index.
    /// A rejected split item is not admitted and incurs no item charge, while
    /// a target conversion failure occurs after that item has been admitted
    /// and charged.
    pub fn to_vec_in<T>(self, session: &mut ConversionSession<'_>) -> Result<Vec<T>, DataListConversionError>
    where
        T: DataConversionTarget,
    {
        let mut source = session
            .admit_scalar_string_source_for(self.source, T::DATA_TYPE)
            .map_err(|source| DataListConversionError::new(0, source))?;
        let mut converted = Vec::new();
        while let Some(item) = source.next_item_for(T::DATA_TYPE) {
            let admitted = item?;
            let source_index = admitted.source_index();
            let value = admitted
                .convert::<T>()
                .map_err(|error| DataListConversionError::new(source_index, error))?;
            converted.push(value);
        }
        Ok(converted)
    }

    /// Converts the first scalar string item using default options.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target type.
    ///
    /// # Returns
    ///
    /// Returns the converted first item. The complete raw source is admitted
    /// against its single-source and cumulative input-byte limits before
    /// scanning, so an overlong tail rejects the whole source before any entry
    /// debit. After admission, later scalar items are neither scanned,
    /// converted, nor validated.
    ///
    /// # Errors
    ///
    /// Returns a missing-value [`DataConversionError`] when normalization
    /// treats the scalar as missing, an empty-collection error when
    /// splitting yields no retained item, or the underlying conversion error.
    #[inline]
    pub fn to_first<T>(self) -> Result<T, DataConversionError>
    where
        T: DataConversionTarget,
    {
        self.to_first_with(ConversionPolicy::default_ref(), ConversionLimits::default_ref())
    }

    /// Converts the first scalar string item using an explicit policy and
    /// limits.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target type.
    ///
    /// # Parameters
    ///
    /// * `policy` - Semantic conversion policy used for parsing.
    /// * `limits` - Value-level and operation-level resource limits.
    ///
    /// # Returns
    ///
    /// Returns the converted first item. The complete raw source is admitted
    /// against its single-source and cumulative input-byte limits before
    /// scanning, so an overlong tail rejects the whole source before any entry
    /// debit. After admission, later scalar items are neither scanned,
    /// converted, nor validated.
    ///
    /// # Errors
    ///
    /// Returns a missing-value [`DataConversionError`] when normalization
    /// treats the scalar as missing, an empty-collection error when
    /// splitting yields no retained item, or the underlying conversion error.
    #[inline]
    pub fn to_first_with<'b, T>(
        self,
        policy: &'b ConversionPolicy,
        limits: &'b ConversionLimits,
    ) -> Result<T, DataConversionError>
    where
        'a: 'b,
        T: DataConversionTarget,
    {
        let mut session = ConversionSession::new(policy, limits);
        self.to_first_in(&mut session)
    }

    /// Converts the first scalar item using an existing conversion session.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target type.
    ///
    /// # Parameters
    ///
    /// * `session` - Session reused for source admission and item conversion.
    ///
    /// # Returns
    ///
    /// Returns the first retained converted value. The complete raw source is
    /// admitted against its single-source and cumulative input-byte limits
    /// before scanning, so an overlong tail rejects the whole source before
    /// any entry debit. After admission, scanning stops at the first retained
    /// item.
    ///
    /// # Errors
    ///
    /// Returns a missing-value, empty-collection, admission, or conversion
    /// error.
    #[inline]
    pub fn to_first_in<T>(self, session: &mut ConversionSession<'_>) -> Result<T, DataConversionError>
    where
        T: DataConversionTarget,
    {
        let mut source = session.admit_scalar_string_source_for(self.source, T::DATA_TYPE)?;
        let first = source
            .next_item_for(T::DATA_TYPE)
            .ok_or(DataConversionError::empty_collection(T::DATA_TYPE))?
            .map_err(DataListConversionError::into_conversion_error)?;
        first.convert::<T>()
    }
}

impl<'a> From<&'a str> for ScalarStringDataConverters<'a> {
    /// Creates a scalar string converter from a string slice.
    ///
    /// # Parameters
    ///
    /// * `source` - Scalar string to borrow.
    ///
    /// # Returns
    ///
    /// A converter borrowing the source for its lifetime.
    #[inline]
    fn from(source: &'a str) -> Self {
        Self::new(source)
    }
}
