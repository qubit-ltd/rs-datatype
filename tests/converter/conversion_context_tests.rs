// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Tests for the conversion-target execution context.

#[cfg(feature = "json")]
use std::collections::HashMap;

use qubit_datatype::AdmittedConversion;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionOperationLimits;
use qubit_datatype::ConversionPolicy;
use qubit_datatype::ConversionResource;
use qubit_datatype::ConversionSession;
use qubit_datatype::ConversionStringWriter;
use qubit_datatype::DataConversionError;
use qubit_datatype::DataConversionTarget;
use qubit_datatype::DataConverter;
use qubit_datatype::DataType;
use qubit_datatype::DataTypeOf;
use qubit_datatype::InvalidValueReason;
#[cfg(feature = "json")]
use qubit_datatype::StructuredConversionLimits;
#[cfg(feature = "json")]
use serde_json::Value;

/// A target that delegates conversion without re-admitting its source.
#[derive(Debug, PartialEq, Eq)]
struct Port(u16);

impl DataTypeOf for Port {
    const DATA_TYPE: DataType = DataType::UInt16;
}

impl DataConversionTarget for Port {
    /// Delegates to the built-in integer conversion through the bound context.
    fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        input.convert::<u16>().map(Self)
    }
}

/// A target that abandons a partially rendered output value.
#[derive(Debug)]
struct RejectedString;

impl DataTypeOf for RejectedString {
    const DATA_TYPE: DataType = DataType::String;
}

/// A target that uses every JSON context operation during one conversion.
#[cfg(feature = "json")]
#[derive(Debug, PartialEq)]
struct JsonRoundTrip(Vec<u8>);

#[cfg(feature = "json")]
impl DataTypeOf for JsonRoundTrip {
    const DATA_TYPE: DataType = DataType::Json;
}

/// A JSON target that delegates its admitted source to `Value`.
#[cfg(feature = "json")]
#[derive(Debug, PartialEq)]
struct JsonValueDelegation(Value);

#[cfg(feature = "json")]
impl DataTypeOf for JsonValueDelegation {
    const DATA_TYPE: DataType = DataType::Json;
}

#[cfg(feature = "json")]
impl DataConversionTarget for JsonValueDelegation {
    fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        input.convert::<Value>().map(Self)
    }
}

/// Delegates through the built-in JSON value decoder, then rejects the target.
#[cfg(feature = "json")]
#[derive(Debug)]
struct JsonValueDecodeFailure;

#[cfg(feature = "json")]
impl DataTypeOf for JsonValueDecodeFailure {
    const DATA_TYPE: DataType = DataType::Json;
}

#[cfg(feature = "json")]
impl DataConversionTarget for JsonValueDecodeFailure {
    fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let from = input.from_type();
        let to = input.to_type();
        let _decoded = input.convert::<Value>()?;
        Err(DataConversionError::invalid(from, to, InvalidValueReason::OutOfRange))
    }
}

/// A StringMap target that delegates to its matching JSON descriptor.
#[cfg(feature = "json")]
#[derive(Debug, PartialEq)]
struct StringMapJsonDelegation(Value);

#[cfg(feature = "json")]
impl DataTypeOf for StringMapJsonDelegation {
    const DATA_TYPE: DataType = DataType::Json;
}

#[cfg(feature = "json")]
impl DataConversionTarget for StringMapJsonDelegation {
    fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        input.convert::<Value>().map(Self)
    }
}

/// A StringMap target that delegates to its matching map descriptor.
#[cfg(feature = "json")]
#[derive(Debug, PartialEq)]
struct StringMapDelegation(HashMap<String, String>);

#[cfg(feature = "json")]
impl DataTypeOf for StringMapDelegation {
    const DATA_TYPE: DataType = DataType::StringMap;
}

#[cfg(feature = "json")]
impl DataConversionTarget for StringMapDelegation {
    fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        input.convert::<HashMap<String, String>>().map(Self)
    }
}

/// A deliberately mismatched StringMap target used to check rejection
/// accounting.
#[cfg(feature = "json")]
#[derive(Debug)]
struct WrongStringMapDelegation;

#[cfg(feature = "json")]
impl DataTypeOf for WrongStringMapDelegation {
    const DATA_TYPE: DataType = DataType::StringMap;
}

#[cfg(feature = "json")]
impl DataConversionTarget for WrongStringMapDelegation {
    fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        input.convert::<Value>().map(|_| Self)
    }
}

/// A JSON target that charges the decoded value twice, encodes it, then fails.
#[cfg(feature = "json")]
#[derive(Debug)]
struct JsonAccountingFailure;

#[cfg(feature = "json")]
impl DataTypeOf for JsonAccountingFailure {
    const DATA_TYPE: DataType = DataType::Json;
}

/// Decodes JSON and returns before any other JSON helper runs.
#[cfg(feature = "json")]
#[derive(Debug)]
struct DecodeJsonOnly;

#[cfg(feature = "json")]
impl DataTypeOf for DecodeJsonOnly {
    const DATA_TYPE: DataType = DataType::Json;
}

#[cfg(feature = "json")]
impl DataConversionTarget for DecodeJsonOnly {
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let text = match input.source() {
            DataConverter::String(value) => value.to_string(),
            _ => return Err(input.unsupported()),
        };
        let _: Value = input.decode_json(text.as_bytes())?;
        Ok(Self)
    }
}

/// Accounts JSON and returns before encoding it.
#[cfg(feature = "json")]
#[derive(Debug)]
struct AccountJsonOnly;

#[cfg(feature = "json")]
impl DataTypeOf for AccountJsonOnly {
    const DATA_TYPE: DataType = DataType::Json;
}

#[cfg(feature = "json")]
impl DataConversionTarget for AccountJsonOnly {
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let value = serde_json::json!([0]);
        input.account_json_value(&value)?;
        Ok(Self)
    }
}

/// Encodes JSON and returns immediately.
#[cfg(feature = "json")]
#[derive(Debug)]
struct EncodeJsonOnly;

#[cfg(feature = "json")]
impl DataTypeOf for EncodeJsonOnly {
    const DATA_TYPE: DataType = DataType::Json;
}

#[cfg(feature = "json")]
impl DataConversionTarget for EncodeJsonOnly {
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let value = serde_json::json!([0]);
        let _ = input.encode_json(&value)?;
        Ok(Self)
    }
}

#[cfg(feature = "json")]
impl DataConversionTarget for JsonAccountingFailure {
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let text = match input.source() {
            DataConverter::String(value) => value.to_string(),
            _ => return Err(input.unsupported()),
        };
        let decoded: Value = input.decode_json(text.as_bytes())?;
        input.account_json_value(&decoded)?;
        let _encoded = input.encode_json(&decoded)?;
        Err(DataConversionError::invalid(
            input.from_type(),
            input.to_type(),
            InvalidValueReason::OutOfRange,
        ))
    }
}

/// Explicitly accounts the materialized source JSON value.
#[cfg(feature = "json")]
#[derive(Debug)]
struct AccountSourceJson;

#[cfg(feature = "json")]
impl DataTypeOf for AccountSourceJson {
    const DATA_TYPE: DataType = DataType::Json;
}

#[cfg(feature = "json")]
impl DataConversionTarget for AccountSourceJson {
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let value = match input.source() {
            DataConverter::String(text) => serde_json::from_str(text).expect("the test source contains valid JSON"),
            _ => return Err(input.unsupported()),
        };
        input.account_json_value(&value)?;
        Ok(Self)
    }
}

#[cfg(feature = "json")]
impl DataConversionTarget for JsonRoundTrip {
    /// Decodes, accounts, and encodes JSON through the bound context.
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let text = match input.source() {
            DataConverter::String(value) => value.to_string(),
            _ => return Err(input.unsupported()),
        };
        let decoded: Value = input.decode_json(text.as_bytes())?;
        input.account_json_value(&decoded)?;
        input.encode_json(&decoded).map(Self)
    }
}

impl DataConversionTarget for RejectedString {
    /// Renders output and then returns a conversion error to exercise rollback.
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let from = input.from_type();
        let to = input.to_type();
        input.write_string(|writer: &mut ConversionStringWriter<'_>| {
            writer.write_str("discard")?;
            Err(DataConversionError::invalid(from, to, InvalidValueReason::OutOfRange))
        })?;
        Ok(Self)
    }
}

/// Verifies nested delegation preserves the outer admission exactly once.
#[test]
fn test_admitted_conversion_does_not_double_charge_top_level_item() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_items(1)
                .max_input_bytes(2)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &limits);

    assert_eq!(DataConverter::from("42").to_in::<Port>(&mut session), Ok(Port(42)));
    assert_eq!(session.items_used(), 1);
    assert_eq!(session.input_bytes_used(), 2);
    assert_eq!(
        DataConverter::from("1")
            .to_in::<Port>(&mut session)
            .expect_err("the second top-level item must exhaust the budget")
            .resource(),
        Some(ConversionResource::Items),
    );
}

/// Verifies context-managed output is transactional when the target rejects it.
#[test]
fn test_context_write_string_rolls_back_rendered_output() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_output_bytes(16).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);

    let error = DataConverter::from("source")
        .to_in::<RejectedString>(&mut session)
        .expect_err("the target must reject its own rendered output");
    assert_eq!(error.from_type(), Some(DataType::String));
    assert_eq!(error.to_type(), DataType::String);
    assert_eq!(session.output_bytes_used(), 0);
}

/// Verifies JSON context operations share type binding and cumulative budgets.
#[cfg(feature = "json")]
#[test]
fn test_context_json_operations_bind_budget_errors_to_the_active_conversion() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_output_bytes(8).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);

    let error = DataConverter::from(r#"{"ok":true}"#)
        .to_in::<JsonRoundTrip>(&mut session)
        .expect_err("encoded JSON should exceed the bound output budget");
    assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
    assert_eq!(error.from_type(), Some(DataType::String));
    assert_eq!(error.to_type(), DataType::Json);
    assert_eq!(session.output_bytes_used(), 0);
    assert!(session.structured_nodes_used() > 0);
}

/// Materialized JSON is admitted before both borrowed and consuming delegation.
#[cfg(feature = "json")]
#[test]
fn test_json_descriptor_delegation_accounts_original_value_once() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(2).build())
        .build();

    for consuming in [false, true] {
        let value = serde_json::json!([0]);
        let mut session = ConversionSession::new(&policy, &limits);
        if consuming {
            assert_eq!(
                DataConverter::from(value.clone()).into_target_in::<JsonValueDelegation>(&mut session),
                Ok(JsonValueDelegation(value.clone()))
            );
        } else {
            assert_eq!(
                DataConverter::from(&value).to_in::<JsonValueDelegation>(&mut session),
                Ok(JsonValueDelegation(value.clone()))
            );
        }
        assert_eq!(session.structured_nodes_used(), 2);
        let error = DataConverter::from("[0]")
            .to_in::<AccountSourceJson>(&mut session)
            .expect_err("String input must reach explicit accounting and exhaust the node budget");
        assert_eq!(error.resource(), Some(ConversionResource::StructuredNodes));
        assert_eq!(error.remaining(), Some(0));
        assert_eq!(session.structured_nodes_used(), 2);
    }
}

/// All admitted materialized JSON and StringMap descriptors charge their source
/// once.
#[cfg(feature = "json")]
#[test]
fn test_matching_structured_descriptor_delegations_charge_source_once() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::default();
    let value = serde_json::json!([0]);
    let mut map = HashMap::new();
    map.insert("k".to_owned(), "v".to_owned());

    for consuming in [false, true] {
        let mut json_session = ConversionSession::new(&policy, &limits);
        let json_result = if consuming {
            DataConverter::from(value.clone()).into_target_in::<JsonValueDelegation>(&mut json_session)
        } else {
            DataConverter::from(&value).to_in::<JsonValueDelegation>(&mut json_session)
        };
        assert_eq!(json_result, Ok(JsonValueDelegation(value.clone())));
        assert_eq!(json_session.structured_nodes_used(), 2);
        assert_eq!(json_session.structured_payload_bytes_used(), 1);

        let mut json_map_session = ConversionSession::new(&policy, &limits);
        let json_map_result = if consuming {
            DataConverter::from(map.clone()).into_target_in::<StringMapJsonDelegation>(&mut json_map_session)
        } else {
            DataConverter::from(&map).to_in::<StringMapJsonDelegation>(&mut json_map_session)
        };
        assert_eq!(
            json_map_result,
            Ok(StringMapJsonDelegation(serde_json::json!({"k": "v"})))
        );
        assert_eq!(json_map_session.structured_nodes_used(), 2);
        assert_eq!(json_map_session.structured_payload_bytes_used(), 2);

        let mut map_session = ConversionSession::new(&policy, &limits);
        let map_result = if consuming {
            DataConverter::from(map.clone()).into_target_in::<StringMapDelegation>(&mut map_session)
        } else {
            DataConverter::from(&map).to_in::<StringMapDelegation>(&mut map_session)
        };
        assert_eq!(map_result, Ok(StringMapDelegation(map.clone())));
        assert_eq!(map_session.structured_nodes_used(), 2);
        assert_eq!(map_session.structured_payload_bytes_used(), 2);
    }
}

/// A rejected descriptor mismatch preserves only source admission usage.
#[cfg(feature = "json")]
#[test]
fn test_string_map_wrong_delegation_preserves_admission_usage() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::default();
    let mut map = HashMap::new();
    map.insert("k".to_owned(), "v".to_owned());

    for consuming in [false, true] {
        let mut wrong_session = ConversionSession::new(&policy, &limits);
        let error = if consuming {
            DataConverter::from(map.clone()).into_target_in::<WrongStringMapDelegation>(&mut wrong_session)
        } else {
            DataConverter::from(&map).to_in::<WrongStringMapDelegation>(&mut wrong_session)
        }
        .expect_err("the delegated Value descriptor differs from the outer StringMap descriptor");
        assert_eq!(error.kind(), qubit_datatype::DataConversionErrorKind::Unsupported);
        assert_eq!(error.from_type(), Some(DataType::StringMap));
        assert_eq!(error.to_type(), DataType::StringMap);
        assert_eq!(wrong_session.structured_nodes_used(), 2);
        assert_eq!(wrong_session.structured_payload_bytes_used(), 2);

        let mut correct_session = ConversionSession::new(&policy, &limits);
        let result = if consuming {
            DataConverter::from(map.clone()).into_target_in::<StringMapDelegation>(&mut correct_session)
        } else {
            DataConverter::from(&map).to_in::<StringMapDelegation>(&mut correct_session)
        };
        assert_eq!(result, Ok(StringMapDelegation(map.clone())));
        assert_eq!(correct_session.structured_nodes_used(), 2);
        assert_eq!(correct_session.structured_payload_bytes_used(), 2);
    }
}

/// Delegating text JSON to Value charges the decoded structure once.
#[cfg(feature = "json")]
#[test]
fn test_text_json_value_delegation_charges_actual_decode() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::default();

    for consuming in [false, true] {
        let mut session = ConversionSession::new(&policy, &limits);
        let result = if consuming {
            DataConverter::from("[0]".to_owned()).into_target_in::<JsonValueDelegation>(&mut session)
        } else {
            DataConverter::from("[0]").to_in::<JsonValueDelegation>(&mut session)
        };
        assert_eq!(result, Ok(JsonValueDelegation(serde_json::json!([0]))));
        assert_eq!(session.structured_nodes_used(), 2);
        assert_eq!(session.structured_payload_bytes_used(), 1);
    }
}

/// A same-descriptor text delegation retains the built-in depth boundary.
#[cfg(feature = "json")]
#[test]
fn test_text_json_same_descriptor_delegation_rejects_excess_depth() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_depth(150).build())
        .build();
    let text = format!("{}0{}", "[".repeat(128), "]".repeat(128));

    for consuming in [false, true] {
        let mut session = ConversionSession::new(&policy, &limits);
        let result = if consuming {
            DataConverter::from(text.clone()).into_target_in::<JsonValueDelegation>(&mut session)
        } else {
            DataConverter::from(text.as_str()).to_in::<JsonValueDelegation>(&mut session)
        };
        let error = result.expect_err("same-descriptor delegation uses built-in text decoding");
        assert_eq!(error.kind(), qubit_datatype::DataConversionErrorKind::InvalidValue);
        assert_eq!(
            error.json_diagnostic().unwrap().category(),
            qubit_datatype::JsonConversionErrorCategory::Deserialize
        );
        assert_eq!(session.items_used(), 1);
        assert_eq!(session.input_bytes_used(), text.len() as u64);
        assert_eq!(session.structured_nodes_used(), 0);
        assert_eq!(session.structured_payload_bytes_used(), 0);
        assert_eq!(session.output_bytes_used(), 0);
    }
}

/// Literal protocol-shaped keys use the same-descriptor built-in delegation.
#[cfg(feature = "json")]
#[test]
fn test_text_json_literal_keys_survive_same_descriptor_value_delegation() {
    let text = r#"{"$serde_json::private::RawValue":"[1]","nested":{"$serde_json::private::Number":"literal"}}"#;
    let expected = serde_json::json!({
        "$serde_json::private::RawValue": "[1]",
        "nested": {"$serde_json::private::Number": "literal"}
    });
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::default();
    let mut session = ConversionSession::new(&policy, &limits);
    let result = DataConverter::from(text)
        .to_in::<JsonValueDelegation>(&mut session)
        .expect("same-descriptor delegation reaches built-in Value decoding");
    assert_eq!(result, JsonValueDelegation(expected));
    assert_eq!(session.structured_nodes_used(), 4);
    assert_eq!(session.structured_payload_bytes_used(), 74);
}

/// A successful built-in decode remains charged when its delegating target
/// fails.
#[cfg(feature = "json")]
#[test]
fn test_successful_builtin_json_decode_keeps_charges_after_target_failure() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::default();
    let mut session = ConversionSession::new(&policy, &limits);
    let error = DataConverter::from("[0]")
        .to_in::<JsonValueDecodeFailure>(&mut session)
        .expect_err("the custom target fails after the built-in Value decode");
    assert_eq!(error.reason(), Some(&InvalidValueReason::OutOfRange));
    assert_eq!(session.items_used(), 1);
    assert_eq!(session.input_bytes_used(), 3);
    assert_eq!(session.structured_nodes_used(), 2);
    assert_eq!(session.structured_payload_bytes_used(), 1);
}

/// JSON helpers charge their own stages and retain successful charges on error.
#[cfg(feature = "json")]
#[test]
fn test_json_helpers_charge_independently_and_keep_successful_usage_on_error() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(6).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    let error = DataConverter::from("[0]")
        .to_in::<JsonAccountingFailure>(&mut session)
        .expect_err("the target's deliberate error follows three successful helper operations");
    assert_eq!(error.reason(), Some(&InvalidValueReason::OutOfRange));
    assert_eq!(session.structured_nodes_used(), 6);
    assert_eq!(session.structured_payload_bytes_used(), 3);
    assert_eq!(session.input_bytes_used(), 3);
    assert_eq!(session.output_bytes_used(), 3);
}

/// Each JSON helper commits its own exact budget delta on success.
#[cfg(feature = "json")]
#[test]
fn test_json_helper_success_budget_deltas_are_observable_per_operation() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::default();

    let mut decode_session = ConversionSession::new(&policy, &limits);
    assert!(
        DataConverter::from("[0]")
            .to_in::<DecodeJsonOnly>(&mut decode_session)
            .is_ok()
    );
    assert_eq!(decode_session.items_used(), 1);
    assert_eq!(decode_session.input_bytes_used(), 3);
    assert_eq!(decode_session.structured_nodes_used(), 2);
    assert_eq!(decode_session.structured_payload_bytes_used(), 1);
    assert_eq!(decode_session.output_bytes_used(), 0);

    let mut account_session = ConversionSession::new(&policy, &limits);
    assert!(
        DataConverter::from("x")
            .to_in::<AccountJsonOnly>(&mut account_session)
            .is_ok()
    );
    assert_eq!(account_session.items_used(), 1);
    assert_eq!(account_session.input_bytes_used(), 1);
    assert_eq!(account_session.structured_nodes_used(), 2);
    assert_eq!(account_session.structured_payload_bytes_used(), 1);
    assert_eq!(account_session.output_bytes_used(), 0);

    let mut encode_session = ConversionSession::new(&policy, &limits);
    assert!(
        DataConverter::from("x")
            .to_in::<EncodeJsonOnly>(&mut encode_session)
            .is_ok()
    );
    assert_eq!(encode_session.items_used(), 1);
    assert_eq!(encode_session.input_bytes_used(), 1);
    assert_eq!(encode_session.structured_nodes_used(), 2);
    assert_eq!(encode_session.structured_payload_bytes_used(), 1);
    assert_eq!(encode_session.output_bytes_used(), 3);
}

/// Public JSON decoding observes the text point limit before parsing.
#[cfg(feature = "json")]
#[test]
fn test_context_json_decode_checks_text_limit_before_parsing() {
    let policy = ConversionPolicy::strict();
    for text in ["null", "\"µ\"", "xxxx", " null "] {
        let limits = ConversionLimits::builder()
            .structured_limits(StructuredConversionLimits::builder().max_text_bytes(3).build())
            .build();
        let mut session = ConversionSession::new(&policy, &limits);
        let error = DataConverter::from(text)
            .to_in::<JsonRoundTrip>(&mut session)
            .expect_err("JSON bytes exceed the text point limit");
        assert_eq!(error.resource(), Some(ConversionResource::StructuredTextBytes));
        assert_eq!(error.from_type(), Some(DataType::String));
        assert_eq!(error.to_type(), DataType::Json);
        assert_eq!(error.configured_limit(), Some(3));
        assert_eq!(error.observed_lower_bound(), Some(text.len() as u64));
        assert_eq!(session.items_used(), 1);
        assert_eq!(session.input_bytes_used(), text.len() as u64);
        assert_eq!(session.structured_nodes_used(), 0);
        assert_eq!(session.structured_payload_bytes_used(), 0);
        assert_eq!(session.output_bytes_used(), 0);
        let builtin = DataConverter::from(text)
            .to_with::<Value>(&policy, &limits)
            .expect_err("the built-in path also checks these bytes first");
        assert_eq!(builtin.resource(), Some(ConversionResource::StructuredTextBytes));
    }
}

/// Text exactly at the configured byte maximum remains accepted.
#[cfg(feature = "json")]
#[test]
fn test_context_json_decode_accepts_text_at_byte_limit() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_text_bytes(4).build())
        .build();
    for text in ["null", "\"µ\""] {
        assert!(DataConverter::from(text).to_with::<Value>(&policy, &limits).is_ok());
        assert!(
            DataConverter::from(text)
                .to_with::<JsonRoundTrip>(&policy, &limits)
                .is_ok()
        );
    }
}

/// A text-limit rejection retains admission but leaves structural work
/// untouched.
#[cfg(feature = "json")]
#[test]
fn test_context_json_decode_text_rejection_allows_later_conversion() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_text_bytes(3).build())
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_items(2)
                .max_input_bytes(5)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    let error = DataConverter::from("null")
        .to_in::<JsonRoundTrip>(&mut session)
        .expect_err("four bytes exceed the point limit");
    assert_eq!(error.resource(), Some(ConversionResource::StructuredTextBytes));
    assert_eq!(session.structured_nodes_used(), 0);
    assert_eq!(session.structured_payload_bytes_used(), 0);
    assert_eq!(session.output_bytes_used(), 0);
    assert!(DataConverter::from("0").to_in::<JsonRoundTrip>(&mut session).is_ok());
    assert_eq!(session.items_used(), 2);
    assert_eq!(session.input_bytes_used(), 5);
    assert_eq!(session.output_bytes_used(), 1);
}
