// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! # Reusable Batch Data Conversion
//!
//! Provides `DataConverters`, a lightweight iterator adapter used to convert
//! batches of common runtime values with the single-value [`DataConverter`]
//! rules.

use super::conversion_session::ConversionSession;
use super::data_conversion_target::DataConversionTarget;
use super::data_converter::DataConverter;
use super::error::DataConversionError;
use super::error::DataListConversionError;
use super::options::ConversionLimits;
use super::options::ConversionPolicy;

/// A lightweight adapter for converting batches of source values.
///
/// `DataConverters` stores an iterator and converts each item through
/// [`DataConverter`]. Borrowed inputs such as `&Vec<T>` and `&[T]` are
/// converted by reference and do not clone the source collection. Owned inputs
/// are consumed, allowing matching target types to reuse their allocations.
///
/// # Type Parameters
///
/// * `I` - Iterator yielding source values for batch conversion.
///
/// # Examples
///
/// ```
/// use qubit_datatype::converter::{
///     DataConverters,
///     DataListConversionError,
/// };
///
/// fn parse_ports(
///     values: &[String],
/// ) -> Result<Vec<u16>, DataListConversionError> {
///     DataConverters::from(values).to_vec()
/// }
///
/// let values = vec![String::from("8080"), String::from("9090")];
/// let ports = parse_ports(&values).expect("all port values should convert");
///
/// assert_eq!(ports, vec![8080, 9090]);
/// assert_eq!(values, vec![String::from("8080"), String::from("9090")]);
/// ```
#[must_use]
#[derive(Debug, Clone)]
pub struct DataConverters<I> {
    /// The iterator of source values.
    sources: I,
    /// Exact source length supplied only by trusted collection adapters.
    trusted_capacity: Option<usize>,
}

impl<I> DataConverters<I>
where
    I: Iterator,
{
    /// Creates a batch converter from an iterator.
    ///
    /// # Parameters
    ///
    /// * `sources` - Iterator that yields values convertible to
    ///   [`DataConverter`].
    ///
    /// # Returns
    ///
    /// Returns a batch converter that consumes the iterator when conversion is
    /// requested.
    #[inline]
    pub fn from_iterator(sources: I) -> Self {
        Self {
            sources,
            trusted_capacity: None,
        }
    }
}

impl<I> DataConverters<I>
where
    I: Iterator,
{
    /// Converts every source item to the requested target type.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target element type.
    ///
    /// # Returns
    ///
    /// Returns converted values in source order. Empty sources return an empty
    /// vector.
    ///
    /// # Errors
    ///
    /// Returns [`DataListConversionError`] with the zero-based failing index
    /// and the original [`DataConversionError`] when any element fails
    /// conversion.
    ///
    /// # Examples
    ///
    /// ```
    /// use qubit_datatype::converter::DataConverters;
    ///
    /// let values = ["1", "0", "true", "FALSE"];
    /// let flags: Vec<bool> = DataConverters::from_iterator(values.iter().copied())
    ///     .to_vec()
    ///     .expect("all flag values should convert");
    ///
    /// assert_eq!(flags, vec![true, false, true, false]);
    /// ```
    #[inline]
    pub fn to_vec<'a, T>(self) -> Result<Vec<T>, DataListConversionError>
    where
        I::Item: Into<DataConverter<'a>>,
        T: DataConversionTarget,
    {
        self.to_vec_with(ConversionPolicy::default_ref(), ConversionLimits::default_ref())
    }

    /// Converts every source item to the requested target type using the
    /// specified policy and limits.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target element type.
    ///
    /// # Parameters
    ///
    /// * `policy` - Semantic conversion policy used for each element.
    /// * `limits` - Value-level and operation-level resource limits.
    ///
    /// # Returns
    ///
    /// Returns converted values in source order. Empty sources return an empty
    /// vector.
    ///
    /// # Errors
    ///
    /// Returns [`DataListConversionError`] with the zero-based failing index
    /// and the original [`DataConversionError`] when any element fails
    /// conversion.
    pub fn to_vec_with<'a, T>(
        self,
        policy: &ConversionPolicy,
        limits: &ConversionLimits,
    ) -> Result<Vec<T>, DataListConversionError>
    where
        I::Item: Into<DataConverter<'a>>,
        T: DataConversionTarget,
    {
        let mut session = ConversionSession::new(policy, limits);
        self.to_vec_in(&mut session)
    }

    /// Converts every source item using an existing conversion session.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target element type.
    ///
    /// # Parameters
    ///
    /// * `session` - Session reused for every item and its cumulative budgets.
    ///
    /// # Returns
    ///
    /// Returns converted values in source order.
    ///
    /// # Errors
    ///
    /// Returns [`DataListConversionError`] at the first failed source index and
    /// stops without converting later sources. On failure, the successfully
    /// converted prefix is dropped, while entry, input, output, and structured
    /// charges already committed to `session` remain in effect. For example,
    /// if the first item converts and the next item's output exceeds its
    /// limit, the first item's output remains charged even though the prefix
    /// is dropped. Accounting staged by the failed sub-operation is rolled
    /// back. Each source is admitted and charged separately as it is converted.
    pub fn to_vec_in<'a, T>(self, session: &mut ConversionSession<'_>) -> Result<Vec<T>, DataListConversionError>
    where
        I::Item: Into<DataConverter<'a>>,
        T: DataConversionTarget,
    {
        let sources = self.sources;
        let capacity = self.trusted_capacity.map_or(0, |capacity| {
            capacity.min(usize::try_from(session.remaining_items()).unwrap_or(usize::MAX))
        });
        let mut converted = Vec::new();
        for (index, source) in sources.enumerate() {
            let value = match source.into().into_target_in::<T>(session) {
                Ok(value) => value,
                Err(source) => {
                    return Err(DataListConversionError::new(index, source));
                }
            };
            if index == 0
                && capacity > 0
                && std::mem::size_of::<T>() > 0
                && capacity <= (64 * 1024) / std::mem::size_of::<T>()
            {
                let _ = converted.try_reserve_exact(capacity);
            }
            converted.push(value);
        }
        Ok(converted)
    }

    /// Converts the first source item to the requested target type.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target type.
    ///
    /// # Returns
    ///
    /// Returns the converted first value. Later source items are neither
    /// converted nor inspected.
    ///
    /// # Errors
    ///
    /// Returns an empty-collection [`DataConversionError`] when the source
    /// iterator is empty. Returns the original single-value conversion error
    /// when the first element cannot be converted.
    ///
    /// # Examples
    ///
    /// ```
    /// use qubit_datatype::converter::DataConverters;
    ///
    /// let values = vec![String::from("42"), String::from("100")];
    /// let first: i32 = DataConverters::from(&values)
    ///     .to_first()
    ///     .expect("first value should convert to i32");
    ///
    /// assert_eq!(first, 42);
    /// ```
    #[inline]
    pub fn to_first<'a, T>(self) -> Result<T, DataConversionError>
    where
        I::Item: Into<DataConverter<'a>>,
        T: DataConversionTarget,
    {
        self.to_first_with(ConversionPolicy::default_ref(), ConversionLimits::default_ref())
    }

    /// Converts the first source item to the requested target type using the
    /// specified policy and limits.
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
    /// Returns the converted first value. Later source items are neither
    /// converted nor inspected.
    ///
    /// # Errors
    ///
    /// Returns an empty-collection [`DataConversionError`] when the source
    /// iterator is empty. Returns the original conversion error when the first
    /// element cannot be converted.
    #[inline]
    pub fn to_first_with<'a, T>(
        self,
        policy: &ConversionPolicy,
        limits: &ConversionLimits,
    ) -> Result<T, DataConversionError>
    where
        I::Item: Into<DataConverter<'a>>,
        T: DataConversionTarget,
    {
        let mut session = ConversionSession::new(policy, limits);
        self.to_first_in(&mut session)
    }

    /// Converts the first source item using an existing conversion session.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Target type.
    ///
    /// # Parameters
    ///
    /// * `session` - Session reused for the first conversion.
    ///
    /// # Returns
    ///
    /// Returns the converted first value.
    ///
    /// # Errors
    ///
    /// Returns an empty-collection error when no source exists, or the
    /// underlying conversion error for the first source.
    #[inline]
    pub fn to_first_in<'a, T>(self, session: &mut ConversionSession<'_>) -> Result<T, DataConversionError>
    where
        I::Item: Into<DataConverter<'a>>,
        T: DataConversionTarget,
    {
        let mut sources = self.sources;
        match sources.next() {
            Some(source) => source.into().into_target_in::<T>(session),
            None => Err(DataConversionError::empty_collection(T::DATA_TYPE)),
        }
    }
}

impl<I> DataConverters<I>
where
    I: ExactSizeIterator,
{
    /// Returns the number of source items remaining in this converter.
    ///
    /// # Returns
    ///
    /// Returns the exact number of items that can still be converted.
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.sources.len()
    }

    /// Returns whether this converter has no source items remaining.
    ///
    /// # Returns
    ///
    /// Returns `true` when [`Self::len`] is zero.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.sources.len() == 0
    }
}

impl<'a, V> From<&'a [V]> for DataConverters<std::slice::Iter<'a, V>> {
    /// Creates a batch converter from a borrowed slice.
    ///
    /// # Parameters
    ///
    /// * `values` - Slice whose elements remain borrowed.
    ///
    /// # Returns
    ///
    /// A converter iterating over borrowed elements without cloning them.
    #[inline]
    fn from(values: &'a [V]) -> Self {
        Self {
            sources: values.iter(),
            trusted_capacity: Some(values.len()),
        }
    }
}

impl<'a, V> From<&'a Vec<V>> for DataConverters<std::slice::Iter<'a, V>> {
    /// Creates a batch converter from a borrowed vector.
    ///
    /// # Parameters
    ///
    /// * `values` - Vector whose elements remain borrowed.
    ///
    /// # Returns
    ///
    /// A converter iterating over borrowed elements without cloning them.
    #[inline]
    fn from(values: &'a Vec<V>) -> Self {
        Self::from(values.as_slice())
    }
}

impl<V> From<Vec<V>> for DataConverters<std::vec::IntoIter<V>> {
    /// Creates a batch converter from an owned vector.
    ///
    /// # Parameters
    ///
    /// * `values` - Vector to consume.
    ///
    /// # Returns
    ///
    /// A converter consuming elements from the vector.
    #[inline(always)]
    fn from(values: Vec<V>) -> Self {
        let trusted_capacity = values.len();
        Self {
            sources: values.into_iter(),
            trusted_capacity: Some(trusted_capacity),
        }
    }
}
