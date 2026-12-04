// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Structured JSON and string-map conversion implementations.

use std::borrow::Cow;
use std::collections::HashMap;

use qubit_budget::MeasuredBudgetError;
use qubit_budget::json::JsonMeasurement;
use qubit_budget::json::JsonValueTransaction;
#[cfg(feature = "json")]
use qubit_json::value::SafeJsonValue;
#[cfg(feature = "json")]
use serde_json::Value;

use super::DataConverter;
use super::internal::CanonicalStringMapPrefix;
#[cfg(feature = "json")]
use super::internal::StringMapVisitor;
use super::internal::canonical_string_map_prefix;
use super::internal::visit_canonical_string_map_after;
#[cfg(feature = "json")]
use super::string_source::normalize;
use crate::converter::BuiltinDataConversionTarget;
use crate::converter::ConversionContext;
use crate::converter::ConversionResource;
use crate::converter::ConversionSession;
use crate::converter::DataConversionError;
#[cfg(any(feature = "json", feature = "url"))]
use crate::converter::StructuredConversionLimits;
use crate::datatype::DataType;

/// Copies only the populated string-map entries, ignoring spare hash capacity.
fn clone_string_map(value: &HashMap<String, String>) -> HashMap<String, String> {
    let mut result = HashMap::with_capacity(value.len());
    for (key, entry_value) in value {
        result.insert(key.clone(), entry_value.clone());
    }
    result
}

/// Accounts one string map and its payload against a conversion session.
///
/// # Parameters
///
/// * `value` - Map whose keys and values are admitted to the structured budget.
/// * `depth` - Nesting depth of the map in the structured value.
/// * `session` - Conversion session whose budget is updated transactionally.
///
/// # Errors
///
/// If admission fails, the fixed-capacity canonical prefix is replayed before
/// any remaining keys are visited in bounded, geometrically growing windows.
/// Early rejection therefore allocates only for the canonical entries reached
/// by the failure. Later diagnostics use canonical key order and do not depend
/// on the map's hasher.
/// Failed admission does not commit the map.
///
/// # Returns
///
/// `Ok(())` after all map entries are admitted and committed.
pub(super) fn account_string_map_structure(
    value: &HashMap<String, String>,
    depth: usize,
    session: &mut ConversionSession<'_>,
) -> Result<(), MeasuredBudgetError<ConversionResource, u64>> {
    account_string_map_entries(
        value.len(),
        depth,
        value.iter(),
        || canonical_string_map_prefix(value.iter()),
        |last_key, visit| visit_canonical_string_map_after(value.iter(), last_key, visit),
        session,
    )
}

/// Accounts a string map from one iterator, replaying failures canonically.
///
/// # Parameters
///
/// * `entry_count` - Number of entries used for the root object measurement.
/// * `depth` - Nesting depth assigned to the root object.
/// * `entries` - Entries checked first in the caller's iteration order.
/// * `canonical_prefix` - Creates the smallest fixed-capacity canonical prefix
///   after a failure.
/// * `canonical_suffix` - Visits ordered windows that follow the prefix after
///   the entire prefix passes admission.
/// * `session` - Conversion session whose budget is updated transactionally.
///
/// # Errors
///
/// Returns the first canonical budget rejection without committing the map.
///
/// # Returns
///
/// `Ok(())` after all entries pass admission and the transaction is committed.
fn account_string_map_entries<'a>(
    entry_count: usize,
    depth: usize,
    entries: impl IntoIterator<Item = (&'a String, &'a String)>,
    canonical_prefix: impl FnOnce() -> CanonicalStringMapPrefix<'a>,
    canonical_suffix: impl FnOnce(
        &str,
        &mut dyn FnMut(
            &'a String,
            &'a String,
        ) -> Result<(), MeasuredBudgetError<ConversionResource, u64>>,
    ) -> Result<(), MeasuredBudgetError<ConversionResource, u64>>,
    session: &mut ConversionSession<'_>,
) -> Result<(), MeasuredBudgetError<ConversionResource, u64>> {
    let admitted = {
        let mut transaction = session.structured_transaction();
        transaction.try_admit(JsonMeasurement::Object {
            depth,
            entries: entry_count,
        })?;
        if admit_string_map_entries(&mut transaction, entries, depth).is_ok() {
            transaction.commit()?;
            true
        } else {
            false
        }
    };
    if admitted {
        return Ok(());
    }

    let mut replay = session.structured_transaction();
    replay.try_admit(JsonMeasurement::Object {
        depth,
        entries: entry_count,
    })?;
    let prefix = canonical_prefix();
    admit_string_map_entries(&mut replay, prefix.iter(), depth)?;
    if prefix.is_full() && entry_count > prefix.len() {
        let last_key = prefix.last_key().expect("a full prefix contains an entry");
        canonical_suffix(last_key, &mut |key, value| {
            admit_string_map_entries(&mut replay, [(key, value)], depth)
        })?;
    }
    replay.commit()
}

/// Stages each map key and value using the same structured measurement rules.
///
/// # Parameters
///
/// * `transaction` - Transaction that accumulates key and value measurements.
/// * `entries` - Map entries to admit in the supplied order.
/// * `depth` - Nesting depth assigned to the containing map.
///
/// # Errors
///
/// Returns the first entry whose key or value exceeds the active budget.
///
/// # Returns
///
/// `Ok(())` when all entries are admitted into the transaction.
fn admit_string_map_entries<'a>(
    transaction: &mut JsonValueTransaction<'_, ConversionResource, u64>,
    entries: impl IntoIterator<Item = (&'a String, &'a String)>,
    depth: usize,
) -> Result<(), MeasuredBudgetError<ConversionResource, u64>> {
    let value_depth = depth.saturating_add(1);
    for (key, value) in entries {
        transaction.try_admit(JsonMeasurement::Key { bytes: key.len() })?;
        transaction.try_admit(JsonMeasurement::String {
            depth: value_depth,
            bytes: value.len(),
        })?;
    }
    Ok(())
}

/// Accounts a materialized JSON value through qubit-json's `JsonTreeReader`.
/// The reader follows the iteration order of each JSON object's representation;
/// rs-budget stages those measurements and commits them transactionally.
///
/// # Parameters
///
/// * `value` - JSON value whose structure is admitted.
/// * `source` - Runtime source type retained in a budget error.
/// * `target` - Requested target type retained in a budget error.
/// * `session` - Conversion session whose budget is updated.
///
/// # Returns
///
/// `Ok(())` after the complete JSON structure is accounted.
///
/// # Errors
///
/// Returns a structured resource-limit error when accounting exceeds a limit.
#[cfg(feature = "json")]
pub(super) fn account_json_structure(
    value: &Value,
    source: DataType,
    target: DataType,
    session: &mut ConversionSession<'_>,
) -> Result<(), DataConversionError> {
    session.account_json_value(source, target, value)
}

/// Enforces the configured normalized structured-text byte limit.
///
/// # Parameters
///
/// * `value` - Normalized text whose byte length is checked.
/// * `from` - Source data type retained in a limit error.
/// * `to` - Target data type retained in a limit error.
/// * `limits` - Structured conversion limits.
///
/// # Returns
///
/// `Ok(())` when `value` is within the configured limit.
///
/// # Errors
///
/// Returns a structured-text budget error when `value` exceeds the configured
/// maximum.
#[inline]
#[cfg(any(feature = "json", feature = "url"))]
pub(super) fn check_structured_text_limit(
    value: &str,
    from: DataType,
    to: DataType,
    limits: &StructuredConversionLimits,
) -> Result<(), DataConversionError> {
    limits.text().check(value).map_err(|error| match error {
        MeasuredBudgetError::Budget(error) => DataConversionError::limit_exceeded(from, to, error),
        MeasuredBudgetError::Quantity { resource, source } => {
            DataConversionError::quantity(from, to, resource, source)
        }
    })
}

/// Converts a borrowed string map to a JSON object with canonical key order.
///
/// # Parameters
///
/// * `value` - String map to clone into the JSON object.
///
/// # Returns
///
/// A JSON object with entries in canonical key order.
#[cfg(feature = "json")]
#[must_use]
pub(super) fn string_map_to_json(value: &HashMap<String, String>) -> Value {
    let mut result = serde_json::Map::new();
    let prefix = canonical_string_map_prefix(value.iter());
    for (key, value) in prefix.iter() {
        result.insert(key.clone(), Value::String(value.clone()));
    }
    if let Some(last_key) = prefix.last_key() {
        visit_canonical_string_map_after(value.iter(), last_key, |key, value| {
            result.insert(key.clone(), Value::String(value.clone()));
            Ok::<(), ()>(())
        })
        .expect("JSON object materialization cannot reject an entry");
    }
    Value::Object(result)
}

/// Converts an owned string map to a JSON object with canonical key order.
///
/// # Parameters
///
/// * `value` - String map whose owned entries are moved into the JSON object.
///
/// # Returns
///
/// A JSON object with entries in canonical key order.
#[cfg(feature = "json")]
#[must_use]
fn string_map_into_json(value: HashMap<String, String>) -> Value {
    let mut entries = value.into_iter().collect::<Vec<_>>();
    // A borrowed sort key cannot outlive this closure, so compare directly.
    #[allow(clippy::unnecessary_sort_by)]
    entries.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
    Value::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key, Value::String(value)))
            .collect(),
    )
}

#[cfg(feature = "json")]
impl BuiltinDataConversionTarget for Value {
    /// Converts a borrowed runtime value to JSON.
    ///
    /// # Parameters
    ///
    /// * `source` - Borrowed runtime value to convert.
    /// * `context` - Conversion policy and resource limits shared with the
    ///   active conversion.
    ///
    /// # Returns
    ///
    /// The converted JSON value.
    ///
    /// # Errors
    ///
    /// Returns missing, unsupported, JSON syntax, normalization, or structured
    /// text-limit errors.
    fn convert_from(
        source: &DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        let policy = context.policy();
        let limits = context.limits();
        match source {
            DataConverter::Json(Cow::Borrowed(value)) => {
                Ok(SafeJsonValue::copy_from(value).into_value())
            }
            DataConverter::Json(Cow::Owned(value)) => {
                Ok(SafeJsonValue::copy_from(value).into_value())
            }
            DataConverter::String(value) => {
                let value = normalize(value, policy, DataType::Json)?;
                check_structured_text_limit(
                    value,
                    source.data_type(),
                    DataType::Json,
                    limits.structured(),
                )?;
                let decoded: Value = context.decode_json(value.as_bytes())?;
                Ok(decoded)
            }
            DataConverter::StringMap(value) => Ok(string_map_to_json(value)),
            DataConverter::Unset(_) => Err(source.missing(DataType::Json)),
            _ => Err(source.unsupported(DataType::Json)),
        }
    }

    /// Converts a runtime value to JSON, consuming it when possible.
    ///
    /// # Parameters
    ///
    /// * `source` - Runtime value to consume.
    /// * `context` - Conversion policy and resource limits shared with the
    ///   active conversion.
    ///
    /// # Returns
    ///
    /// The converted JSON value; owned JSON and StringMap sources reuse their
    /// transferable storage.
    ///
    /// # Errors
    ///
    /// Returns the same conversion errors as [`Self::convert_from`].
    #[inline]
    fn convert_owned(
        source: DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        match source {
            DataConverter::Json(Cow::Borrowed(value)) => {
                Ok(SafeJsonValue::copy_from(value).into_value())
            }
            DataConverter::Json(Cow::Owned(value)) => Ok(value),
            DataConverter::StringMap(Cow::Borrowed(value)) => Ok(string_map_to_json(value)),
            DataConverter::StringMap(Cow::Owned(value)) => Ok(string_map_into_json(value)),
            source => Self::convert_from(&source, context),
        }
    }
}

impl BuiltinDataConversionTarget for HashMap<String, String> {
    /// Converts a borrowed runtime value to a string map.
    ///
    /// # Parameters
    ///
    /// * `source` - Borrowed runtime value to convert.
    /// * `context` - Conversion policy and resource limits shared with the
    ///   active conversion.
    ///
    /// # Returns
    ///
    /// A map whose keys and values are strings.
    ///
    /// # Errors
    ///
    /// Returns missing, unsupported, JSON shape, duplicate-key, normalization,
    /// or structured text-limit errors.
    fn convert_from(
        source: &DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        #[cfg(feature = "json")]
        let policy = context.policy();
        #[cfg(feature = "json")]
        let limits = context.limits();
        #[cfg(not(feature = "json"))]
        let _ = context;
        match source {
            DataConverter::StringMap(Cow::Borrowed(value)) => Ok(clone_string_map(value)),
            DataConverter::StringMap(Cow::Owned(value)) => Ok(clone_string_map(value)),
            #[cfg(feature = "json")]
            DataConverter::String(value) => {
                let value = normalize(value, policy, DataType::StringMap)?;
                check_structured_text_limit(
                    value,
                    source.data_type(),
                    DataType::StringMap,
                    limits.structured(),
                )?;
                let decoded = context.decode_json_seed(StringMapVisitor, value.as_bytes())?;
                Ok(decoded)
            }
            DataConverter::Unset(_) => Err(source.missing(DataType::StringMap)),
            _ => Err(source.unsupported(DataType::StringMap)),
        }
    }

    /// Converts a runtime value to a string map, consuming it when possible.
    ///
    /// # Parameters
    ///
    /// * `source` - Runtime value to consume.
    /// * `context` - Conversion policy and resource limits shared with the
    ///   active conversion.
    ///
    /// # Returns
    ///
    /// The converted map; an owned string map reuses its storage.
    ///
    /// # Errors
    ///
    /// Returns the same conversion errors as [`Self::convert_from`].
    #[inline]
    fn convert_owned(
        source: DataConverter<'_>,
        context: &mut ConversionContext<'_, '_>,
    ) -> Result<Self, DataConversionError> {
        match source {
            DataConverter::StringMap(Cow::Borrowed(value)) => Ok(clone_string_map(&value)),
            DataConverter::StringMap(Cow::Owned(value)) => Ok(value),
            source => Self::convert_from(&source, context),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::account_string_map_entries;
    use crate::converter::ConversionLimits;
    use crate::converter::ConversionOperationLimits;
    use crate::converter::ConversionPolicy;
    use crate::converter::ConversionResource;
    use crate::converter::ConversionSession;
    use crate::converter::data_converter::internal::canonical_string_map_prefix;

    /// Confirms caller iteration order cannot change canonical replay details.
    #[test]
    fn test_string_map_budget_error_is_order_independent_for_ordered_iterators() {
        let entries = [
            (String::from("a"), String::from("short")),
            (String::from("bbb"), String::from("longer")),
        ];
        let forward = entries
            .iter()
            .map(|(key, value)| (key, value))
            .collect::<Vec<_>>();
        let reverse = forward.iter().rev().copied().collect::<Vec<_>>();
        let limits = ConversionLimits::builder()
            .operation_limits(
                ConversionOperationLimits::builder()
                    .max_structured_payload_bytes(4)
                    .build(),
            )
            .build();
        let policy = ConversionPolicy::default();

        let measure = |ordered: Vec<(&String, &String)>| {
            let mut session = ConversionSession::new(&policy, &limits);
            let error = account_string_map_entries(
                entries.len(),
                1,
                ordered,
                || canonical_string_map_prefix(entries.iter().map(|(key, value)| (key, value))),
                |last_key, visit| {
                    visit_canonical_string_map_after(
                        entries
                            .iter()
                            .map(|(key, value)| (key, value))
                            .collect::<Vec<_>>(),
                        last_key,
                        visit,
                    )
                },
                &mut session,
            )
            .expect_err("the four-byte payload limit should reject the map");

            assert_eq!(session.structured_nodes_used(), 0);
            assert_eq!(session.structured_payload_bytes_used(), 0);
            (
                *error.resource(),
                error
                    .budget_error()
                    .expect("budget error")
                    .configured_limit(),
                error.budget_error().expect("budget error").requested(),
                error.budget_error().expect("budget error").remaining(),
            )
        };

        let forward_error = measure(forward);
        let reverse_error = measure(reverse);
        let expected = (
            ConversionResource::StructuredPayloadBytes,
            4,
            Some(5),
            Some(3),
        );
        assert_eq!(forward_error, expected);
        assert_eq!(reverse_error, expected);
    }
}
