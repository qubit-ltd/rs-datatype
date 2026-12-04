// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Execution capability bound to one admitted data conversion.

#[cfg(feature = "json")]
use serde::Deserialize;
#[cfg(feature = "json")]
use serde::Serialize;
#[cfg(feature = "json")]
use serde::de::DeserializeSeed;
#[cfg(feature = "json")]
use serde_json::Value;

use super::conversion_session::ConversionSession;
use super::conversion_string_writer::ConversionStringWriter;
use super::error::DataConversionError;
use super::options::ConversionLimits;
use super::options::ConversionPolicy;
use crate::datatype::DataType;

/// Executes one target conversion after its top-level source was admitted.
///
/// A context binds the runtime source and target types to every budgeted
/// operation it exposes. The framework and crate-private built-in adapters use
/// it for conversion execution, JSON processing, and transactional String
/// output without exposing raw accounting primitives to downstream targets.
#[must_use]
pub(crate) struct ConversionContext<'session, 'policy> {
    /// Shared session whose budget backs the current target conversion.
    session: &'session mut ConversionSession<'policy>,
    /// Runtime type of the admitted source value.
    from: DataType,
    /// Runtime type requested by the active target conversion.
    to: DataType,
}

impl<'session, 'policy> ConversionContext<'session, 'policy> {
    /// Creates a context for a source that has completed top-level admission.
    ///
    /// # Parameters
    ///
    /// * `session` - Mutable accounting session backing this conversion.
    /// * `from` - Runtime type of the admitted source value.
    /// * `to` - Runtime type requested by the active target conversion.
    ///
    /// # Returns
    ///
    /// A context that binds the session budget to the source and target types.
    #[inline]
    pub(crate) fn new(session: &'session mut ConversionSession<'policy>, from: DataType, to: DataType) -> Self {
        Self { session, from, to }
    }

    /// Returns the policy shared by the active conversion.
    ///
    /// # Returns
    ///
    /// The immutable policy governing this conversion.
    #[must_use = "the conversion policy should be inspected"]
    #[inline]
    pub const fn policy(&self) -> &'policy ConversionPolicy {
        self.session.policy()
    }

    /// Returns the resource limits shared by the active conversion.
    ///
    /// # Returns
    ///
    /// The immutable resource limits governing this conversion.
    #[must_use = "the conversion limits should be inspected"]
    #[inline]
    pub const fn limits(&self) -> &'policy ConversionLimits {
        self.session.limits()
    }

    /// Returns the runtime type requested by the active target conversion.
    ///
    /// # Returns
    ///
    /// The requested target data type.
    #[inline]
    pub const fn to_type(&self) -> DataType {
        self.to
    }

    /// Decodes JSON while charging this conversion's structured budget.
    ///
    /// # Errors
    ///
    /// Returns a JSON syntax, deserialization, or resource-limit error whose
    /// type context is bound to this conversion.
    ///
    /// # Returns
    ///
    /// The deserialized value when decoding succeeds.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Rust value type produced by deserialization.
    ///
    /// # Parameters
    ///
    /// * `input` - UTF-8 JSON bytes to deserialize under the shared budget.
    #[cfg(feature = "json")]
    #[inline]
    pub fn decode_json<'de, T>(&mut self, input: &'de [u8]) -> Result<T, DataConversionError>
    where
        T: Deserialize<'de>,
    {
        self.session.decode_json(self.from, self.to, input)
    }

    /// Decodes a JSON value with literal keys and last-value-wins duplicates.
    ///
    /// # Parameters
    ///
    /// * `input` - UTF-8 JSON bytes to decode under the shared budget.
    #[cfg(feature = "json")]
    #[inline]
    pub(crate) fn decode_json_value(&mut self, input: &[u8]) -> Result<Value, DataConversionError> {
        self.session.decode_json_value(self.from, self.to, input)
    }

    /// Decodes JSON through a seed while charging this conversion's budget.
    ///
    /// # Errors
    ///
    /// Returns a JSON syntax, deserialization, or resource-limit error whose
    /// type context is bound to this conversion.
    ///
    /// # Returns
    ///
    /// The value constructed by the seed when decoding succeeds.
    ///
    /// # Type Parameters
    ///
    /// * `S` - Seed type that determines the deserialized value type.
    ///
    /// # Parameters
    ///
    /// * `seed` - Deserializer seed that constructs the requested value.
    /// * `input` - UTF-8 JSON bytes to deserialize under the shared budget.
    #[cfg(feature = "json")]
    #[inline]
    pub fn decode_json_seed<'de, S>(&mut self, seed: S, input: &'de [u8]) -> Result<S::Value, DataConversionError>
    where
        S: DeserializeSeed<'de>,
    {
        self.session.decode_json_seed(self.from, self.to, seed, input)
    }

    /// Accounts an existing JSON value against this conversion's structure
    /// budget.
    ///
    /// # Errors
    ///
    /// Returns a structured resource-limit error whose type context is bound
    /// to this conversion.
    ///
    /// # Returns
    ///
    /// `()` when the JSON value fits within the structured budget.
    ///
    /// # Parameters
    ///
    /// * `value` - Materialized JSON value to account against the budget.
    #[cfg(feature = "json")]
    #[inline]
    pub fn account_json_value(&mut self, value: &Value) -> Result<(), DataConversionError> {
        self.session.account_json_value(self.from, self.to, value)
    }

    /// Encodes JSON through this conversion's structured and output budgets.
    ///
    /// # Errors
    ///
    /// Returns a serialization or resource-limit error whose type context is
    /// bound to this conversion.
    ///
    /// # Returns
    ///
    /// The serialized JSON bytes when encoding succeeds.
    ///
    /// # Type Parameters
    ///
    /// * `T` - Serializable Rust value type.
    ///
    /// # Parameters
    ///
    /// * `value` - Value to serialize under the shared structured and output
    ///   budgets.
    #[cfg(feature = "json")]
    #[inline]
    pub fn encode_json<T>(&mut self, value: &T) -> Result<Vec<u8>, DataConversionError>
    where
        T: Serialize + ?Sized,
    {
        self.session.encode_json(self.from, self.to, value)
    }

    /// Renders one String transactionally under this conversion's output
    /// budget.
    ///
    /// # Errors
    ///
    /// Returns the renderer's conversion error or an output resource error;
    /// failed rendering does not consume output bytes.
    ///
    /// # Returns
    ///
    /// The rendered String when rendering succeeds.
    ///
    /// # Type Parameters
    ///
    /// * `F` - Renderer closure type.
    ///
    /// # Parameters
    ///
    /// * `render` - Closure that writes the output using the bounded writer.
    #[inline]
    pub fn write_string<F>(&mut self, render: F) -> Result<String, DataConversionError>
    where
        F: FnOnce(&mut ConversionStringWriter<'_>) -> Result<(), DataConversionError>,
    {
        self.session.write_string(self.from, self.to, render)
    }

    /// Returns the runtime type of the admitted source.
    ///
    /// # Returns
    ///
    /// The admitted source data type.
    #[inline]
    pub(crate) const fn source_type(&self) -> DataType {
        self.from
    }

    /// Admits built-in owned String output without allocating another buffer.
    ///
    /// # Errors
    ///
    /// Returns an output resource error whose type context is bound to this
    /// conversion.
    ///
    /// # Returns
    ///
    /// `()` when the requested output bytes are admitted.
    ///
    /// # Parameters
    ///
    /// * `amount` - Number of output bytes to admit.
    #[inline]
    pub(crate) fn admit_output_bytes(&mut self, amount: usize) -> Result<(), DataConversionError> {
        self.session.admit_output_bytes(self.from, self.to, amount)
    }

    /// Checks a minimum output-byte requirement without consuming capacity.
    ///
    /// # Parameters
    ///
    /// * `minimum` - Minimum number of output bytes that must fit in the
    ///   remaining budget.
    ///
    /// # Returns
    ///
    /// `()` when the requested minimum is available.
    ///
    /// # Errors
    ///
    /// Returns an output resource error when the remaining budget is below
    /// `minimum`.
    #[cfg(any(feature = "big-integer", feature = "big-decimal"))]
    #[inline]
    pub(crate) fn check_output_bytes(&self, minimum: u64) -> Result<(), DataConversionError> {
        self.session.check_output_bytes(self.from, self.to, minimum)
    }
}
