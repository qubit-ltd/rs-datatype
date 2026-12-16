// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Structured conversion tests.

use std::collections::HashMap;
#[cfg(feature = "duration")]
use std::time::Duration;

#[cfg(feature = "big-decimal")]
use bigdecimal::BigDecimal;
#[cfg(feature = "big-integer")]
use num_bigint::BigInt;
#[cfg(feature = "json")]
use qubit_budget::json::JsonMeasurement;
#[cfg(feature = "json")]
use qubit_datatype::AdmittedConversion;
#[cfg(any(feature = "converter", feature = "json", feature = "url"))]
use qubit_datatype::ConversionLimits;
#[cfg(any(feature = "converter", feature = "json"))]
use qubit_datatype::ConversionOperationLimits;
#[cfg(any(feature = "converter", feature = "json", feature = "url"))]
use qubit_datatype::ConversionPolicy;
#[cfg(any(feature = "converter", feature = "json", feature = "url"))]
use qubit_datatype::ConversionResource;
#[cfg(any(feature = "converter", feature = "json"))]
use qubit_datatype::ConversionSession;
use qubit_datatype::DataConversionError;
#[cfg(feature = "json")]
use qubit_datatype::DataConversionTarget;
use qubit_datatype::DataConverter;
#[cfg(feature = "json")]
use qubit_datatype::DataFormat;
use qubit_datatype::DataType;
#[cfg(feature = "json")]
use qubit_datatype::DataTypeOf;
use qubit_datatype::InvalidValueReason;
#[cfg(feature = "json")]
use qubit_datatype::JsonConversionErrorCategory;
#[cfg(any(feature = "json", feature = "url"))]
use qubit_datatype::StructuredConversionLimits;
#[cfg(any(feature = "url", feature = "json"))]
use qubit_datatype::converter::DataConversionErrorKind;
#[cfg(feature = "time")]
use time::Date;
#[cfg(feature = "time")]
use time::PrimitiveDateTime;
#[cfg(feature = "time")]
use time::Time;
#[cfg(feature = "time")]
use time::UtcDateTime;
#[cfg(feature = "url")]
use url::Url;

#[cfg(feature = "json")]
#[derive(Debug, PartialEq, Eq)]
struct StringMapTarget(HashMap<String, String>);

#[cfg(feature = "json")]
impl DataTypeOf for StringMapTarget {
    const DATA_TYPE: DataType = DataType::StringMap;
}

#[cfg(feature = "json")]
impl DataConversionTarget for StringMapTarget {
    fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        input.convert::<HashMap<String, String>>().map(Self)
    }
}

#[cfg(feature = "json")]
#[derive(Debug)]
struct DecodeJsonTarget;

#[cfg(feature = "json")]
impl DataTypeOf for DecodeJsonTarget {
    const DATA_TYPE: DataType = DataType::Json;
}

#[cfg(feature = "json")]
impl DataConversionTarget for DecodeJsonTarget {
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let source = match input.source() {
            DataConverter::String(text) => text.as_bytes().to_vec(),
            _ => return Err(input.unsupported()),
        };
        input.decode_json::<serde_json::Value>(&source).map(|_| Self)
    }
}

/// Assert an invalid-syntax error with exact source and target types.
fn assert_invalid_syntax<T>(result: Result<T, DataConversionError>, to: DataType, expected: &'static str) {
    let matches_expected = matches!(
        &result,
        Err(error) if error.from_type() == Some(DataType::String)
            && error.to_type() == to
            && matches!(
                error.reason(),
                Some(InvalidValueReason::InvalidSyntax {
                expected: actual_expected }) if *actual_expected == expected
    )
    );
    assert!(matches_expected, "unexpected result: {:?}", result.err());
}

/// Assert an invalid error with exact source type, target type, and reason.
#[cfg(any(feature = "big-integer", feature = "json", feature = "duration"))]
fn assert_invalid_reason<T>(result: Result<T, DataConversionError>, to: DataType, expected_reason: InvalidValueReason) {
    assert!(matches!(
        result,
        Err(error) if error.from_type() == Some(DataType::String)
            && error.to_type() == to && error.reason() == Some(&expected_reason),
    ));
}

/// Asserts that a conversion fails because the expected budget resource was
/// exceeded.
#[cfg(feature = "json")]
fn assert_budget_resource<T>(result: Result<T, DataConversionError>, expected: ConversionResource) {
    let error = match result {
        Ok(_) => panic!("conversion should exceed the configured budget"),
        Err(error) => error,
    };
    assert_eq!(error.resource(), Some(expected));
}

#[cfg(feature = "json")]
fn assert_json_structure_case(
    text: &str,
    value: serde_json::Value,
    structured_limits: StructuredConversionLimits,
    expected_resource: Option<ConversionResource>,
) {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder().structured_limits(structured_limits).build();
    let text_result = DataConverter::from(text).to_with::<serde_json::Value>(&policy, &limits);
    let value_result = DataConverter::from(&value).to_with::<serde_json::Value>(&policy, &limits);

    for result in [text_result, value_result] {
        match expected_resource {
            Some(resource) => {
                let error = result.expect_err("the configured structural limit should reject the value");
                assert_eq!(error.resource(), Some(resource));
            }
            None => {
                assert!(result.is_ok(), "the value should fit its structural limits: {result:?}");
            }
        }
    }
}

/// Contrasts JSON Value and StringMap JSON decoding contracts.
#[cfg(feature = "json")]
#[test]
fn test_json_and_string_map_have_distinct_decode_contracts() {
    use qubit_datatype::JsonConversionErrorCategory;

    let duplicate = r#"{"a":"first","a":"last"}"#;

    let value = DataConverter::from(duplicate)
        .to::<serde_json::Value>()
        .expect("JSON Value follows serde_json duplicate-key behavior");
    assert_eq!(value["a"], "last");
    let error = DataConverter::from(duplicate)
        .to::<HashMap<String, String>>()
        .expect_err("StringMap rejects duplicate object keys");
    assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
    assert_eq!(
        error.json_diagnostic().expect("decode diagnosis").category(),
        JsonConversionErrorCategory::Deserialize
    );

    for input in ["[\"value\"]", r#"{"a":1}"#] {
        assert!(DataConverter::from(input).to::<serde_json::Value>().is_ok());
        let error = DataConverter::from(input)
            .to::<HashMap<String, String>>()
            .expect_err("StringMap accepts only objects with string values");
        assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
        assert_eq!(
            error.json_diagnostic().expect("decode diagnosis").category(),
            JsonConversionErrorCategory::Deserialize
        );
        assert!(
            DataConverter::from(input.to_owned())
                .into_target::<serde_json::Value>()
                .is_ok()
        );
        let owned_error = DataConverter::from(input.to_owned())
            .into_target::<HashMap<String, String>>()
            .expect_err("consuming StringMap accepts only string-valued objects");
        assert_eq!(owned_error.kind(), DataConversionErrorKind::InvalidValue);
        assert_eq!(
            owned_error.json_diagnostic().expect("decode diagnosis").category(),
            JsonConversionErrorCategory::Deserialize
        );
    }

    let owned_value = DataConverter::from(duplicate.to_owned())
        .into_target::<serde_json::Value>()
        .expect("consuming JSON Value follows serde_json duplicate-key behavior");
    assert_eq!(owned_value["a"], "last");
    let owned_error = DataConverter::from(duplicate.to_owned())
        .into_target::<HashMap<String, String>>()
        .expect_err("consuming StringMap rejects duplicate keys");
    assert_eq!(owned_error.kind(), DataConversionErrorKind::InvalidValue);
    assert_eq!(
        owned_error.json_diagnostic().expect("decode diagnosis").category(),
        JsonConversionErrorCategory::Deserialize
    );
}

#[cfg(feature = "json")]
#[test]
fn test_json_text_preserves_literal_protocol_keys_and_round_trips() {
    let text = r#"{"$serde_json::private::RawValue":"[1]","nested":{"$serde_json::private::Number":"literal","extra":true},"duplicate":1,"duplicate":2}"#;
    let expected = serde_json::json!({
        "$serde_json::private::RawValue": "[1]",
        "nested": {"$serde_json::private::Number": "literal", "extra": true},
        "duplicate": 2
    });
    let borrowed = DataConverter::from(text).to_in::<serde_json::Value>(&mut ConversionSession::new(
        &ConversionPolicy::strict(),
        &ConversionLimits::default(),
    ));
    assert_eq!(borrowed.expect("literal protocol-shaped members decode"), expected);

    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::default();
    let mut session = ConversionSession::new(&policy, &limits);
    let consumed = DataConverter::from(text.to_owned())
        .into_target_in::<serde_json::Value>(&mut session)
        .expect("consuming conversion uses the same built-in decoder");
    assert_eq!(consumed, expected);

    let delegated = DataConverter::from(text)
        .to_in::<serde_json::Value>(&mut ConversionSession::new(
            &ConversionPolicy::strict(),
            &ConversionLimits::default(),
        ))
        .expect("same-descriptor delegation reaches the built-in target");
    assert_eq!(delegated, expected);
    let encoded = DataConverter::from(&consumed)
        .to::<String>()
        .expect("the materialized object re-encodes");
    let redecoded = DataConverter::from(encoded.as_str())
        .to::<serde_json::Value>()
        .expect("encoded text re-decodes through the built-in literal-key path");
    assert_eq!(redecoded, expected);
}

#[cfg(feature = "json")]
#[test]
fn test_json_text_preserves_in_domain_arbitrary_precision_number() {
    let input = r#"{"amount":12345678901234567890.12345678901234567890}"#;
    let parser_probe: serde_json::Value = serde_json::from_str(input).expect("the source is valid JSON");
    let decoded = DataConverter::from(input)
        .to::<serde_json::Value>()
        .expect("the strict in-domain decimal token materializes");
    assert_eq!(decoded, parser_probe);
    let parser_probe_number = parser_probe["amount"].to_string();
    if parser_probe_number.as_str() == "12345678901234567890.12345678901234567890" {
        assert_eq!(
            decoded["amount"].to_string(),
            "12345678901234567890.12345678901234567890"
        );
    }
}

/// Tests that structured text conversions enforce the configured byte limit.
#[cfg(feature = "json")]
#[test]
fn test_data_converter_rejects_oversize_structured_text() {
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_text_bytes(2).build())
        .build();

    assert!(
        DataConverter::from("[]")
            .to_with::<serde_json::Value>(&policy, &limits)
            .is_ok()
    );
    let error = DataConverter::from("[0]")
        .to_with::<serde_json::Value>(&policy, &limits)
        .expect_err("three input bytes must exceed the configured limit");
    assert_eq!(error.from_type(), Some(DataType::String));
    assert_eq!(error.to_type(), DataType::Json);
    assert_eq!(error.resource(), Some(ConversionResource::StructuredTextBytes));
    assert_eq!(error.configured_limit(), Some(2));
    assert_eq!(error.observed_lower_bound(), Some(3));

    assert!(
        DataConverter::from("{}")
            .to_with::<HashMap<String, String>>(&policy, &limits)
            .is_ok()
    );
    let error = DataConverter::from(r#"{"a":"b"}"#)
        .to_with::<HashMap<String, String>>(&policy, &limits)
        .expect_err("nine input bytes must exceed the configured limit");
    assert_eq!(error.to_type(), DataType::StringMap);
    assert_eq!(error.resource(), Some(ConversionResource::StructuredTextBytes));
    assert_eq!(error.configured_limit(), Some(2));
    assert_eq!(error.observed_lower_bound(), Some(9));
}

/// Contrasts reusable value-template limits with built-in source-text limits.
#[cfg(feature = "json")]
#[test]
fn test_structured_limit_contract_distinguishes_template_and_source_text() {
    let structured = StructuredConversionLimits::builder().max_text_bytes(2).build();
    assert!(
        structured
            .value()
            .check_point(JsonMeasurement::String { depth: 1, bytes: 3 })
            .is_err()
    );
    let limits = ConversionLimits::builder().structured_limits(structured).build();
    let policy = ConversionPolicy::strict();
    let value = serde_json::Value::String("abc".to_owned());
    let actual = DataConverter::from(&value)
        .to_with::<serde_json::Value>(&policy, &limits)
        .expect("materialized values do not use the source-text point limit");
    assert_eq!(actual, value);
    let error = DataConverter::from("\"abc\"")
        .to_with::<serde_json::Value>(&policy, &limits)
        .expect_err("the normalized JSON source text exceeds two bytes");
    assert_eq!(error.kind(), DataConversionErrorKind::LimitExceeded);
    assert_eq!(error.resource(), Some(ConversionResource::StructuredTextBytes));
    assert_eq!(error.configured_limit(), Some(2));
}

/// Tests that JSON text decoding enforces every configured structural point
/// limit before constructing a target value.
#[cfg(feature = "json")]
#[test]
fn test_data_converter_rejects_json_text_exceeding_structure_limits() {
    let policy = ConversionPolicy::default();
    let depth_limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_depth(2).build())
        .build();
    assert_budget_resource(
        DataConverter::from("[[0]]").to_with::<serde_json::Value>(&policy, &depth_limits),
        ConversionResource::StructuredDepth,
    );

    let sequence_limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_sequence_items(1).build())
        .build();
    assert_budget_resource(
        DataConverter::from("[0,1]").to_with::<serde_json::Value>(&policy, &sequence_limits),
        ConversionResource::SequenceItems,
    );

    let map_limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_map_entries(1).build())
        .build();
    assert_budget_resource(
        DataConverter::from(r#"{"first":"1","second":"2"}"#).to_with::<HashMap<String, String>>(&policy, &map_limits),
        ConversionResource::MapEntries,
    );
}

#[cfg(feature = "json")]
#[test]
fn test_data_converter_structure_limit_root_container_and_zero_boundaries() {
    let nested = serde_json::json!([[1], [2]]);
    assert_json_structure_case(
        "[[1],[2]]",
        nested.clone(),
        StructuredConversionLimits::builder()
            .max_depth(3)
            .max_sequence_items(2)
            .build(),
        None,
    );
    assert_json_structure_case(
        "[[1],[2]]",
        nested.clone(),
        StructuredConversionLimits::builder()
            .max_depth(2)
            .max_sequence_items(2)
            .build(),
        Some(ConversionResource::StructuredDepth),
    );
    assert_json_structure_case(
        "[[1],[2]]",
        nested,
        StructuredConversionLimits::builder()
            .max_depth(3)
            .max_sequence_items(1)
            .build(),
        Some(ConversionResource::SequenceItems),
    );

    assert_json_structure_case(
        "1",
        serde_json::json!(1),
        StructuredConversionLimits::builder().max_depth(1).build(),
        None,
    );
    assert_json_structure_case(
        "1",
        serde_json::json!(1),
        StructuredConversionLimits::builder().max_depth(0).build(),
        Some(ConversionResource::StructuredDepth),
    );

    assert_json_structure_case(
        "[]",
        serde_json::json!([]),
        StructuredConversionLimits::builder()
            .max_depth(1)
            .max_sequence_items(0)
            .build(),
        None,
    );
    assert_json_structure_case(
        "[1]",
        serde_json::json!([1]),
        StructuredConversionLimits::builder()
            .max_depth(2)
            .max_sequence_items(0)
            .build(),
        Some(ConversionResource::SequenceItems),
    );

    assert_json_structure_case(
        "{}",
        serde_json::json!({}),
        StructuredConversionLimits::builder()
            .max_depth(1)
            .max_map_entries(0)
            .build(),
        None,
    );
    assert_json_structure_case(
        "{\"key\":0}",
        serde_json::json!({"key": 0}),
        StructuredConversionLimits::builder()
            .max_depth(2)
            .max_map_entries(0)
            .build(),
        Some(ConversionResource::MapEntries),
    );
}

/// Documents depth boundaries for structural admission and the text
/// deserializer.
#[cfg(feature = "json")]
#[test]
fn test_json_depth_boundaries_distinguish_structure_and_text_deserializer() {
    let policy = ConversionPolicy::strict();
    let default_limits = ConversionLimits::default();
    let extended_limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_depth(150).build())
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_structured_nodes(10_000)
                .build(),
        )
        .build();
    let text_at_depth = |depth: usize| format!("{}0{}", "[".repeat(depth - 1), "]".repeat(depth - 1));
    let object_text_at_depth = |depth: usize| format!("{}0{}", r#"{"x":"#.repeat(depth - 1), "}".repeat(depth - 1));
    let value_at_depth =
        |depth: usize| (1..depth).fold(serde_json::json!(0), |value, _| serde_json::Value::Array(vec![value]));
    let object_value_at_depth =
        |depth: usize| (1..depth).fold(serde_json::json!(0), |value, _| serde_json::json!({"x": value}));

    for (depth, make_text, make_value) in [
        (
            128,
            &text_at_depth as &dyn Fn(usize) -> String,
            &value_at_depth as &dyn Fn(usize) -> serde_json::Value,
        ),
        (128, &object_text_at_depth, &object_value_at_depth),
    ] {
        let text = make_text(depth);
        let value = make_value(depth);
        for limits in [&default_limits, &extended_limits] {
            assert!(
                DataConverter::from(text.as_str())
                    .to_with::<serde_json::Value>(&policy, limits)
                    .is_ok()
            );
            assert!(
                DataConverter::from(text.as_str())
                    .to_with::<DecodeJsonTarget>(&policy, limits)
                    .is_ok()
            );
            assert!(
                DataConverter::from(&value)
                    .to_with::<serde_json::Value>(&policy, limits)
                    .is_ok()
            );
            assert!(
                DataConverter::from(value.clone())
                    .into_target_with::<serde_json::Value>(&policy, limits)
                    .is_ok()
            );
        }
    }

    for (make_text, make_value) in [
        (
            &text_at_depth as &dyn Fn(usize) -> String,
            &value_at_depth as &dyn Fn(usize) -> serde_json::Value,
        ),
        (&object_text_at_depth, &object_value_at_depth),
    ] {
        let text_129 = make_text(129);
        let value_129 = make_value(129);
        for (label, limits) in [("default", &default_limits), ("extended", &extended_limits)] {
            if label == "default" {
                let mut session = ConversionSession::new(&policy, limits);
                let error = DataConverter::from(text_129.as_str())
                    .to_in::<serde_json::Value>(&mut session)
                    .expect_err("default structural admission rejects depth 129");
                assert_eq!(error.resource(), Some(ConversionResource::StructuredDepth));
                assert_eq!(session.structured_nodes_used(), 0);
                let mut custom_session = ConversionSession::new(&policy, limits);
                let custom_error = DataConverter::from(text_129.as_str())
                    .to_in::<DecodeJsonTarget>(&mut custom_session)
                    .expect_err("default structural admission rejects custom decode_json depth 129");
                assert_eq!(custom_error.resource(), Some(ConversionResource::StructuredDepth));
                assert_eq!(custom_session.structured_nodes_used(), 0);
                let mut borrowed_session = ConversionSession::new(&policy, limits);
                let borrowed_error = DataConverter::from(&value_129)
                    .to_in::<serde_json::Value>(&mut borrowed_session)
                    .expect_err("default structural admission rejects materialized depth 129");
                assert_eq!(borrowed_error.resource(), Some(ConversionResource::StructuredDepth));
                assert_eq!(borrowed_session.structured_nodes_used(), 0);
                let mut consuming_session = ConversionSession::new(&policy, limits);
                let consuming_error = DataConverter::from(value_129.clone())
                    .into_target_in::<serde_json::Value>(&mut consuming_session)
                    .expect_err("default structural admission rejects consuming depth 129");
                assert_eq!(consuming_error.resource(), Some(ConversionResource::StructuredDepth));
                assert_eq!(consuming_session.structured_nodes_used(), 0);
            } else {
                let mut builtin_session = ConversionSession::new(&policy, limits);
                let builtin_error = DataConverter::from(text_129.as_str())
                    .to_in::<serde_json::Value>(&mut builtin_session)
                    .expect_err("built-in text decoding retains the serde_json depth boundary");
                assert_eq!(builtin_error.kind(), DataConversionErrorKind::InvalidValue);
                assert_eq!(
                    builtin_error.json_diagnostic().unwrap().category(),
                    JsonConversionErrorCategory::Deserialize
                );
                assert_eq!(builtin_session.structured_nodes_used(), 0);
                let mut session = ConversionSession::new(&policy, limits);
                let error = DataConverter::from(text_129.as_str())
                    .to_in::<DecodeJsonTarget>(&mut session)
                    .expect_err("custom decode_json uses the locked text deserializer");
                assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
                assert_eq!(
                    error.json_diagnostic().unwrap().category(),
                    JsonConversionErrorCategory::Deserialize
                );
                assert_eq!(session.structured_nodes_used(), 0);
                let mut consuming_builtin_session = ConversionSession::new(&policy, limits);
                let consuming_builtin_error = DataConverter::from(text_129.clone())
                    .into_target_in::<serde_json::Value>(&mut consuming_builtin_session)
                    .expect_err("consuming built-in text decoding has the same depth boundary");
                assert_eq!(consuming_builtin_error.kind(), DataConversionErrorKind::InvalidValue);
                assert_eq!(
                    consuming_builtin_error.json_diagnostic().unwrap().category(),
                    JsonConversionErrorCategory::Deserialize
                );
                assert_eq!(consuming_builtin_session.structured_nodes_used(), 0);
                assert!(
                    DataConverter::from(&value_129)
                        .to_with::<serde_json::Value>(&policy, limits)
                        .is_ok()
                );
                assert!(
                    DataConverter::from(value_129.clone())
                        .into_target_with::<serde_json::Value>(&policy, limits)
                        .is_ok()
                );
            }
        }
    }

    for (make_text, make_value) in [
        (
            &text_at_depth as &dyn Fn(usize) -> String,
            &value_at_depth as &dyn Fn(usize) -> serde_json::Value,
        ),
        (&object_text_at_depth, &object_value_at_depth),
    ] {
        let text_151 = make_text(151);
        let value_151 = make_value(151);
        for limits in [&default_limits, &extended_limits] {
            let mut text_session = ConversionSession::new(&policy, limits);
            let text_error = DataConverter::from(text_151.as_str())
                .to_in::<serde_json::Value>(&mut text_session)
                .expect_err("structural admission rejects depth 151");
            assert_eq!(text_error.resource(), Some(ConversionResource::StructuredDepth));
            assert_eq!(text_session.structured_nodes_used(), 0);
            let mut borrowed_session = ConversionSession::new(&policy, limits);
            let borrowed_error = DataConverter::from(&value_151)
                .to_in::<serde_json::Value>(&mut borrowed_session)
                .expect_err("borrowed materialized tree exceeds structural depth");
            assert_eq!(borrowed_error.resource(), Some(ConversionResource::StructuredDepth));
            assert_eq!(borrowed_session.structured_nodes_used(), 0);
            let mut consuming_session = ConversionSession::new(&policy, limits);
            let consuming_error = DataConverter::from(value_151.clone())
                .into_target_in::<serde_json::Value>(&mut consuming_session)
                .expect_err("consuming materialized tree exceeds structural depth");
            assert_eq!(consuming_error.resource(), Some(ConversionResource::StructuredDepth));
            assert_eq!(consuming_session.structured_nodes_used(), 0);
            let mut custom_session = ConversionSession::new(&policy, limits);
            let custom_error = DataConverter::from(text_151.as_str())
                .to_in::<DecodeJsonTarget>(&mut custom_session)
                .expect_err("custom decode_json admission rejects depth 151");
            assert_eq!(custom_error.resource(), Some(ConversionResource::StructuredDepth));
            assert_eq!(custom_session.structured_nodes_used(), 0);
        }
    }

    let text_128 = text_at_depth(128);
    assert!(
        DataConverter::from(text_128.as_str())
            .to_with::<DecodeJsonTarget>(&policy, &extended_limits)
            .is_ok()
    );
    let text_129 = text_at_depth(129);
    let mut custom_session = ConversionSession::new(&policy, &extended_limits);
    let custom_error = DataConverter::from(text_129.as_str())
        .to_in::<DecodeJsonTarget>(&mut custom_session)
        .expect_err("custom text deserialization reports its decoder error");
    assert_eq!(custom_error.kind(), DataConversionErrorKind::InvalidValue);
    assert_eq!(custom_session.structured_nodes_used(), 0);
}

/// Verifies a built-in text-depth failure retains earlier admissions only.
#[cfg(feature = "json")]
#[test]
fn test_json_text_depth_failure_keeps_prior_charges_transactional() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_depth(150).build())
        .build();
    let too_deep = format!("{}0{}", "[".repeat(128), "]".repeat(128));
    let mut session = ConversionSession::new(&policy, &limits);
    DataConverter::from("[1]")
        .to_in::<serde_json::Value>(&mut session)
        .expect("the first value is admitted");
    let nodes_before = session.structured_nodes_used();
    let payload_before = session.structured_payload_bytes_used();
    let output_before = session.output_bytes_used();

    let error = DataConverter::from(too_deep.as_str())
        .to_in::<serde_json::Value>(&mut session)
        .expect_err("the built-in text decoder rejects container 129");

    assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
    assert_eq!(
        error.json_diagnostic().unwrap().category(),
        JsonConversionErrorCategory::Deserialize
    );
    assert_eq!(session.items_used(), 2);
    assert_eq!(session.input_bytes_used(), 3 + too_deep.len() as u64);
    assert_eq!(session.structured_nodes_used(), nodes_before);
    assert_eq!(session.structured_payload_bytes_used(), payload_before);
    assert_eq!(session.output_bytes_used(), output_before);
}

/// Verifies StringMap-to-String rejects a known map size before JSON traversal.
#[cfg(feature = "json")]
#[test]
fn test_data_converter_string_map_limit_precedes_serialization() {
    let source = HashMap::from([
        ("first".to_owned(), "1".to_owned()),
        ("second".to_owned(), "2".to_owned()),
    ]);
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_map_entries(1).build())
        .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(1).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    DataConverter::from("null")
        .to_in::<serde_json::Value>(&mut session)
        .expect("the seed conversion consumes the cumulative structured-node budget");
    assert_eq!(session.structured_nodes_used(), 1);
    let output_before = session.output_bytes_used();
    let nodes_before = session.structured_nodes_used();
    let payload_before = session.structured_payload_bytes_used();
    let items_before = session.items_used();
    let map_entries_before = source.len();
    let error = DataConverter::from(&source)
        .to_in::<String>(&mut session)
        .expect_err("the map entry limit must reject the complete source size");

    assert_eq!(error.resource(), Some(ConversionResource::MapEntries));
    assert_eq!(error.configured_limit(), Some(1));
    assert_eq!(error.observed_lower_bound(), Some(2));
    assert_eq!(error.observation_is_exact(), Some(true));
    assert_eq!(source.len(), map_entries_before);
    assert_eq!(error.from_type(), Some(DataType::StringMap));
    assert_eq!(error.to_type(), DataType::String);
    assert_eq!(session.items_used(), items_before + 1);
    assert_eq!(session.output_bytes_used(), output_before);
    assert_eq!(session.structured_nodes_used(), nodes_before);
    assert_eq!(session.structured_payload_bytes_used(), payload_before);
}

/// Verifies StringMap length limits accept an empty map and exact boundary.
#[cfg(feature = "json")]
#[test]
fn test_data_converter_string_map_limit_accepts_empty_and_exact_boundary() {
    let policy = ConversionPolicy::default();
    let empty_limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_map_entries(0).build())
        .build();
    assert_eq!(
        DataConverter::from(&HashMap::<String, String>::new())
            .to_with::<String>(&policy, &empty_limits)
            .expect("empty map fits a zero-entry limit"),
        "{}",
    );

    let source = HashMap::from([("b".to_owned(), "2".to_owned()), ("a".to_owned(), "1".to_owned())]);
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_map_entries(2).build())
        .build();
    assert_eq!(
        DataConverter::from(&source)
            .to_with::<String>(&policy, &limits)
            .expect("map exactly at the entry limit should serialize"),
        r#"{"a":"1","b":"2"}"#,
    );
}

/// Confirms failed map measurement replays keys canonically and rolls back.
#[cfg(feature = "json")]
#[test]
fn test_string_map_budget_error_is_order_independent() {
    let source = HashMap::from([
        ("bbb".to_owned(), "longer".to_owned()),
        ("a".to_owned(), "short".to_owned()),
    ]);
    let policy = ConversionPolicy::default();

    let check_failure = |limits: ConversionLimits, expected: ConversionResource, limit: u64| {
        let mut session = ConversionSession::new(&policy, &limits);
        let error = DataConverter::from(&source)
            .to_in::<HashMap<String, String>>(&mut session)
            .expect_err("the map should exceed the selected structural budget");
        assert_eq!(error.resource(), Some(expected));
        assert_eq!(error.configured_limit(), Some(limit));
        assert_eq!(error.observed_lower_bound(), None);
        assert_eq!(error.requested(), Some(5));
        assert_eq!(error.remaining(), Some(3));
        assert_eq!(session.structured_nodes_used(), 0);
        assert_eq!(session.structured_payload_bytes_used(), 0);
        assert_eq!(session.items_used(), 1);
    };

    let node_and_payload_limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_text_bytes(4).build())
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_structured_nodes(1)
                .max_structured_payload_bytes(4)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &node_and_payload_limits);
    let error = DataConverter::from(&source)
        .to_in::<HashMap<String, String>>(&mut session)
        .expect_err("both the node and payload budgets reject the first sorted value");
    assert_eq!(error.resource(), Some(ConversionResource::StructuredNodes));
    assert_eq!(error.configured_limit(), Some(1));
    assert_eq!(error.observed_lower_bound(), None);
    assert_eq!(error.requested(), Some(1));
    assert_eq!(error.remaining(), Some(0));
    assert_eq!(session.structured_nodes_used(), 0);
    assert_eq!(session.structured_payload_bytes_used(), 0);

    check_failure(
        ConversionLimits::builder()
            .operation_limits(
                ConversionOperationLimits::builder()
                    .max_structured_payload_bytes(4)
                    .build(),
            )
            .build(),
        ConversionResource::StructuredPayloadBytes,
        4,
    );

    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_text_bytes(15).build())
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_structured_nodes(3)
                .max_structured_payload_bytes(15)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    let converted = DataConverter::from(&source)
        .to_in::<HashMap<String, String>>(&mut session)
        .expect("exact node and payload budgets should accept the map");
    assert_eq!(converted, source);
    assert_eq!(session.structured_nodes_used(), 3);
    assert_eq!(session.structured_payload_bytes_used(), 15);

    let limited = ConversionLimits::builder()
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_structured_payload_bytes(4)
                .build(),
        )
        .build();
    for target in [0, 1, 2, 3] {
        let mut session = ConversionSession::new(&policy, &limited);
        let result = match target {
            0 => DataConverter::from(&source)
                .to_in::<HashMap<String, String>>(&mut session)
                .map(|_| ()),
            1 => DataConverter::from(source.clone())
                .into_target_in::<HashMap<String, String>>(&mut session)
                .map(|_| ()),
            2 => DataConverter::from(&source)
                .to_in::<serde_json::Value>(&mut session)
                .map(|_| ()),
            _ => DataConverter::from(&source)
                .to_in::<StringMapTarget>(&mut session)
                .map(|_| ()),
        };
        let error = result.expect_err(&format!("StringMap API {target} must use shared structure admission"));
        assert_eq!(error.resource(), Some(ConversionResource::StructuredPayloadBytes));
        assert_eq!(error.configured_limit(), Some(4));
        assert_eq!(error.observed_lower_bound(), None);
        assert_eq!(error.requested(), Some(5));
        assert_eq!(error.remaining(), Some(3));
        assert_eq!(session.structured_nodes_used(), 0);
        assert_eq!(session.structured_payload_bytes_used(), 0);
        assert_eq!(session.items_used(), 1);
    }

    let text = r#"{"a":"short","bbb":"longer"}"#;
    let limits = ConversionLimits::builder()
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_structured_payload_bytes(4)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    let error = DataConverter::from(text)
        .to_in::<HashMap<String, String>>(&mut session)
        .expect_err("parsed map exceeds the payload limit");
    assert_eq!(error.resource(), Some(ConversionResource::StructuredPayloadBytes));
    assert_eq!(error.configured_limit(), Some(4));
    assert_eq!(error.observed_lower_bound(), None);
    assert_eq!(error.requested(), Some(5));
    assert_eq!(error.remaining(), Some(3));
    assert_eq!(session.input_bytes_used(), text.len() as u64);
    assert_eq!(session.items_used(), 1);
    assert_eq!(session.structured_nodes_used(), 0);
    assert_eq!(session.structured_payload_bytes_used(), 0);
    assert_eq!(
        DataConverter::from("ok").to_in::<String>(&mut session),
        Ok("ok".to_owned()),
    );
    assert_eq!(session.items_used(), 2);
    assert_eq!(session.structured_nodes_used(), 0);
}

/// JSON object budget diagnostics follow preserve-order insertion order.
#[cfg(feature = "json")]
#[test]
fn test_json_tree_string_map_budget_follows_object_insertion_order_and_rolls_back() {
    let policy = ConversionPolicy::default();
    for reverse in [false, true] {
        let mut object = serde_json::Map::new();
        let entries = if reverse { ["bbb", "a"] } else { ["a", "bbb"] };
        for key in entries {
            object.insert(key.to_owned(), serde_json::Value::String(String::new()));
        }
        let iteration_keys = object.keys().cloned().collect::<Vec<_>>();
        assert_eq!(iteration_keys.len(), 2);
        let first_key_len = iteration_keys[0].len() as u64;
        let second_key_len = iteration_keys[1].len() as u64;
        let mut remaining = 1;
        let rejected_key_len = iteration_keys
            .iter()
            .map(|key| key.len() as u64)
            .find(|key_len| {
                if *key_len > remaining {
                    true
                } else {
                    remaining -= key_len;
                    false
                }
            })
            .expect("the one-byte payload budget must reject one map key");
        let json = serde_json::Value::Object(object);

        let node_limits = ConversionLimits::builder()
            .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(1).build())
            .build();
        let mut session = ConversionSession::new(&policy, &node_limits);
        let error = DataConverter::from(&json)
            .to_in::<serde_json::Value>(&mut session)
            .expect_err("node limit rejects first child");
        assert_eq!(error.resource(), Some(ConversionResource::StructuredNodes));
        assert_eq!(error.requested(), Some(1));
        assert_eq!(session.structured_nodes_used(), 0);
        assert_eq!(session.structured_payload_bytes_used(), 0);

        let payload_limits = ConversionLimits::builder()
            .operation_limits(
                ConversionOperationLimits::builder()
                    .max_structured_payload_bytes(1)
                    .build(),
            )
            .build();
        let mut session = ConversionSession::new(&policy, &payload_limits);
        let error = DataConverter::from(&json)
            .to_in::<serde_json::Value>(&mut session)
            .expect_err("the first key that exceeds the remaining payload limit is rejected");
        assert_eq!(error.resource(), Some(ConversionResource::StructuredPayloadBytes));
        assert_eq!(error.requested(), Some(rejected_key_len));
        assert_eq!(error.remaining(), Some(remaining));
        assert_eq!(session.structured_nodes_used(), 0);
        assert_eq!(session.structured_payload_bytes_used(), 0);

        let forward_limits = ConversionLimits::builder()
            .operation_limits(
                ConversionOperationLimits::builder()
                    .max_structured_payload_bytes(first_key_len + second_key_len)
                    .build(),
            )
            .build();
        let mut session = ConversionSession::new(&policy, &forward_limits);
        DataConverter::from(&json)
            .to_in::<serde_json::Value>(&mut session)
            .expect("forward traversal with enough payload budget should succeed");
        assert_eq!(session.structured_nodes_used(), 3);
        assert_eq!(session.structured_payload_bytes_used(), first_key_len + second_key_len);
    }
}

/// Verifies a known over-limit map keeps cumulative usage and source context.
#[cfg(feature = "json")]
#[test]
fn test_data_converter_string_map_limit_rejects_owned_map_without_budget_changes() {
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_map_entries(1).build())
        .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(8).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    DataConverter::from("null")
        .to_in::<serde_json::Value>(&mut session)
        .expect("seed conversion should consume one structured node");
    DataConverter::from("seed")
        .to_in::<String>(&mut session)
        .expect("seed conversion should consume output bytes");
    let initial_nodes = session.structured_nodes_used();
    let initial_output = session.output_bytes_used();

    let source = HashMap::from([
        ("first".to_owned(), "1".to_owned()),
        ("second".to_owned(), "2".to_owned()),
    ]);
    let error = DataConverter::from(source)
        .into_target_in::<String>(&mut session)
        .expect_err("owned map exceeds the configured entry limit");

    assert_eq!(error.resource(), Some(ConversionResource::MapEntries));
    assert_eq!(error.from_type(), Some(DataType::StringMap));
    assert_eq!(error.to_type(), DataType::String);
    assert_eq!(session.structured_nodes_used(), initial_nodes);
    assert_eq!(session.output_bytes_used(), initial_output);
}

/// Tests that JSON text decoding consumes the shared structural node budget.
#[cfg(feature = "json")]
#[test]
fn test_data_converter_json_text_accumulates_structured_nodes_in_session() {
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(2).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);

    DataConverter::from("[0]")
        .to_in::<serde_json::Value>(&mut session)
        .expect("the first two JSON nodes should fit");
    assert_budget_resource(
        DataConverter::from("0").to_in::<serde_json::Value>(&mut session),
        ConversionResource::StructuredNodes,
    );
}

/// Verifies that a rejected JSON value leaves staged structure available to a
/// subsequent conversion while retaining the source input charge.
#[cfg(feature = "json")]
#[test]
fn test_failed_json_conversion_keeps_input_and_rolls_back_structure() {
    let policy = ConversionPolicy::default();
    let structured_node_limit = 2;
    let limits = ConversionLimits::builder()
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_structured_nodes(structured_node_limit)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &limits);

    let error = DataConverter::from("[0,1]")
        .to_in::<serde_json::Value>(&mut session)
        .expect_err("three JSON nodes must exceed the configured limit of two");
    assert_eq!(error.kind(), DataConversionErrorKind::LimitExceeded);
    assert_eq!(error.resource(), Some(ConversionResource::StructuredNodes));
    assert_eq!(error.configured_limit(), Some(structured_node_limit));
    assert_eq!(session.items_used(), 1);
    assert_eq!(session.input_bytes_used(), "[0,1]".len() as u64);
    assert_eq!(session.structured_nodes_used(), 0);

    let value = DataConverter::from("[0]")
        .to_in::<serde_json::Value>(&mut session)
        .expect("rolled-back structure budget must remain reusable");
    assert_eq!(value, serde_json::json!([0]));
    assert_eq!(session.structured_nodes_used(), 2);
}

/// Tests that structured-source budget enforcement does not depend on source
/// ownership or whether the target type changes.
#[cfg(feature = "json")]
#[test]
fn test_data_converter_structured_budget_is_content_invariant() {
    let policy = ConversionPolicy::default();
    let json_limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(1).build())
        .build();
    let json = serde_json::json!(["value"]);
    assert_budget_resource(
        DataConverter::from(&json).to_with::<serde_json::Value>(&policy, &json_limits),
        ConversionResource::StructuredNodes,
    );
    assert_budget_resource(
        DataConverter::from(json).into_target_with::<serde_json::Value>(&policy, &json_limits),
        ConversionResource::StructuredNodes,
    );

    let map_limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(1).build())
        .build();
    let map = HashMap::from([("key".to_owned(), "value".to_owned())]);
    assert_budget_resource(
        DataConverter::from(&map).to_with::<HashMap<String, String>>(&policy, &map_limits),
        ConversionResource::StructuredNodes,
    );
    assert_budget_resource(
        DataConverter::from(map).into_target_with::<HashMap<String, String>>(&policy, &map_limits),
        ConversionResource::StructuredNodes,
    );

    let string_limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(1).build())
        .build();
    let json = serde_json::json!(["value"]);
    assert_budget_resource(
        DataConverter::from(json).into_target_with::<String>(&policy, &string_limits),
        ConversionResource::StructuredNodes,
    );
}

/// Tests that URL parsing enforces the configured structured text byte limit.
#[cfg(feature = "url")]
#[test]
fn test_data_converter_rejects_oversize_url_text() {
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_text_bytes(14).build())
        .build();

    assert_eq!(
        DataConverter::from("https://a.test").to_with::<Url>(&policy, &limits),
        Ok(Url::parse("https://a.test").expect("test URL should parse")),
    );
    let error = DataConverter::from("https://a.test/x")
        .to_with::<Url>(&policy, &limits)
        .expect_err("sixteen input bytes must exceed the configured limit");
    assert_eq!(error.to_type(), DataType::Url);
    assert_eq!(error.resource(), Some(ConversionResource::StructuredTextBytes));
    assert_eq!(error.configured_limit(), Some(14));
    assert_eq!(error.observed_lower_bound(), Some(16));
}

/// Test rejection boundaries for char text independent of optional features.
#[test]
fn test_data_converter_char_rejects_noncanonical_text() {
    for value in ["", "ab"] {
        assert_invalid_syntax(
            DataConverter::from(value).to::<char>(),
            DataType::Char,
            "one Unicode scalar value",
        );
    }
}

#[test]
#[cfg(feature = "time")]
fn test_data_converter_time_targets_reject_noncanonical_text() {
    assert_invalid_syntax(
        DataConverter::from("2026/07/12").to::<Date>(),
        DataType::Date,
        "YYYY-MM-DD",
    );
    assert_invalid_syntax(
        DataConverter::from("10:11:12.1234567890").to::<Time>(),
        DataType::Time,
        "HH:MM:SS[.fraction]",
    );
    assert_invalid_syntax(
        DataConverter::from("2026-07-12 10:11:12").to::<PrimitiveDateTime>(),
        DataType::DateTime,
        "YYYY-MM-DDTHH:MM:SS[.fraction]",
    );
    assert_invalid_syntax(
        DataConverter::from("2026-07-12T10:11:12").to::<UtcDateTime>(),
        DataType::Instant,
        "RFC 3339 timestamp with offset and at most nine fractional digits",
    );
}

#[test]
#[cfg(feature = "big-integer")]
fn test_data_converter_big_integer_rejects_fractional_text() {
    assert_invalid_reason(
        DataConverter::from("1.5").to::<BigInt>(),
        DataType::BigInteger,
        InvalidValueReason::PrecisionLoss,
    );
}

#[test]
#[cfg(feature = "big-decimal")]
fn test_data_converter_big_decimal_rejects_malformed_text() {
    assert_invalid_syntax(
        DataConverter::from("1.2.3").to::<BigDecimal>(),
        DataType::BigDecimal,
        "decimal number with optional exponent",
    );
}

#[test]
#[cfg(feature = "url")]
fn test_data_converter_url_rejects_noncanonical_text() {
    assert_invalid_syntax(
        DataConverter::from("relative/path").to::<Url>(),
        DataType::Url,
        "absolute URL",
    );
}

#[test]
#[cfg(feature = "json")]
fn test_data_converter_json_targets_reject_noncanonical_text() {
    assert_invalid_reason(
        DataConverter::from("{").to::<serde_json::Value>(),
        DataType::Json,
        InvalidValueReason::Deserialization {
            format: DataFormat::Json,
        },
    );
    for value in [r#"{"key":1}"#, r#"{"key":"one","key":"two"}"#] {
        assert_invalid_reason(
            DataConverter::from(value).to::<HashMap<String, String>>(),
            DataType::StringMap,
            InvalidValueReason::Deserialization {
                format: DataFormat::Json,
            },
        );
    }
    assert_invalid_reason(
        DataConverter::from("[]").to::<HashMap<String, String>>(),
        DataType::StringMap,
        InvalidValueReason::Deserialization {
            format: DataFormat::Json,
        },
    );
    assert_invalid_reason(
        DataConverter::from(r#"{"key":"value"} []"#).to::<HashMap<String, String>>(),
        DataType::StringMap,
        InvalidValueReason::Deserialization {
            format: DataFormat::Json,
        },
    );
}

#[test]
fn test_data_converter_duration_rejects_noncanonical_text() {
    for value in [" 1s", "+1s", "1.5s"] {
        assert_invalid_syntax(
            DataConverter::from(value).to::<Duration>(),
            DataType::Duration,
            "[0-9]+(ns|us|µs|μs|ms|s|min|h|d)",
        );
    }
    assert_invalid_reason(
        DataConverter::from("1fortnight").to::<Duration>(),
        DataType::Duration,
        InvalidValueReason::UnsupportedDurationUnit,
    );
}

/// Test that string-map identity conversion only needs `converter`.
#[test]
fn test_data_converter_string_map_identity_without_json() {
    let source = HashMap::from([("key".to_owned(), "value".to_owned())]);
    let converted: HashMap<String, String> = DataConverter::from(&source)
        .to()
        .expect("a string map should convert to itself");

    assert_eq!(converted, source);
}

/// Verifies both StringMap identity APIs enforce structured admission budgets.
#[test]
fn test_string_map_identity_enforces_structured_budget() {
    let source = HashMap::from([("key".to_owned(), "value".to_owned())]);
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_structured_nodes(1).build())
        .build();

    let mut borrowed_session = ConversionSession::new(&policy, &limits);
    let borrowed_error = DataConverter::from(&source)
        .to_in::<HashMap<String, String>>(&mut borrowed_session)
        .expect_err("borrowed identity conversion must be rejected by the structured-node budget");
    assert_eq!(borrowed_error.resource(), Some(ConversionResource::StructuredNodes));
    assert_eq!(borrowed_session.structured_nodes_used(), 0);
    assert_eq!(borrowed_session.structured_payload_bytes_used(), 0);

    let mut consuming_session = ConversionSession::new(&policy, &limits);
    let consuming_error = DataConverter::from(source)
        .into_target_in::<HashMap<String, String>>(&mut consuming_session)
        .expect_err("consuming identity conversion must be rejected by the structured-node budget");
    assert_eq!(consuming_error.resource(), Some(ConversionResource::StructuredNodes));
    assert_eq!(consuming_session.structured_nodes_used(), 0);
    assert_eq!(consuming_session.structured_payload_bytes_used(), 0);
}

/// Verifies consuming string-map conversion reuses owned value storage while
/// a borrowed source remains independently owned.
#[test]
fn test_data_converter_consuming_string_map_identity_reuses_owned_storage() {
    let source = HashMap::from([("key".to_owned(), "owned payload".to_owned())]);
    let source_pointer = source.get("key").expect("test map should contain key").as_ptr();
    let converted = DataConverter::from(source)
        .into_target::<HashMap<String, String>>()
        .expect("owned string map identity conversion should succeed");
    assert_eq!(
        converted.get("key").expect("converted map should contain key").as_ptr(),
        source_pointer,
    );

    let borrowed = HashMap::from([("key".to_owned(), "borrowed payload".to_owned())]);
    let borrowed_pointer = borrowed.get("key").expect("test map should contain key").as_ptr();
    let converted = DataConverter::from(&borrowed)
        .into_target::<HashMap<String, String>>()
        .expect("borrowed string map identity conversion should succeed");
    assert_ne!(
        converted.get("key").expect("converted map should contain key").as_ptr(),
        borrowed_pointer,
    );
}

/// Verifies consuming JSON conversion reuses owned string storage.
#[test]
#[cfg(feature = "json")]
fn test_data_converter_consuming_json_identity_reuses_owned_storage() {
    let source = serde_json::Value::String("owned payload".to_owned());
    let source_pointer = source.as_str().expect("test JSON should contain a string").as_ptr();
    let converted = DataConverter::from(source)
        .into_target::<serde_json::Value>()
        .expect("owned JSON identity conversion should succeed");

    assert_eq!(
        converted
            .as_str()
            .expect("converted JSON should contain a string")
            .as_ptr(),
        source_pointer,
    );
}

/// Verifies consuming StringMap-to-JSON conversion emits object members in
/// canonical key order.
#[test]
#[cfg(feature = "json")]
fn test_data_converter_consuming_string_map_to_json_orders_keys() {
    let source = (0..64)
        .find_map(|_| {
            let source = HashMap::from([
                ("zeta".to_owned(), "last".to_owned()),
                ("alpha".to_owned(), "first".to_owned()),
                ("omega".to_owned(), "middle".to_owned()),
                ("beta".to_owned(), "second".to_owned()),
            ]);
            let keys = source.keys().map(String::as_str).collect::<Vec<_>>();
            (!keys.is_sorted()).then_some(source)
        })
        .expect("randomized HashMap iteration should produce a noncanonical order");

    let converted = DataConverter::from(source)
        .into_target::<serde_json::Value>()
        .expect("owned string map should convert to JSON");

    assert_eq!(
        converted.to_string(),
        r#"{"alpha":"first","beta":"second","omega":"middle","zeta":"last"}"#,
    );
}

/// Verifies borrowed StringMap-to-JSON conversion emits object members in
/// canonical key order.
#[test]
#[cfg(feature = "json")]
fn test_data_converter_borrowed_string_map_to_json_orders_keys() {
    let source = HashMap::from([
        ("zeta".to_owned(), "last".to_owned()),
        ("alpha".to_owned(), "first".to_owned()),
        ("omega".to_owned(), "middle".to_owned()),
        ("beta".to_owned(), "second".to_owned()),
    ]);

    let converted = DataConverter::from(&source)
        .to::<serde_json::Value>()
        .expect("borrowed string map should convert to JSON");

    assert_eq!(
        converted.to_string(),
        r#"{"alpha":"first","beta":"second","omega":"middle","zeta":"last"}"#,
    );
}

/// Verifies consuming StringMap-to-JSON conversion preserves value storage.
#[test]
#[cfg(feature = "json")]
fn test_data_converter_consuming_string_map_to_json_reuses_storage() {
    let source = HashMap::from([("alpha".to_owned(), "first".to_owned())]);
    let source_pointer = source.get("alpha").expect("test map should contain alpha").as_ptr();

    let converted = DataConverter::from(source)
        .into_target::<serde_json::Value>()
        .expect("owned string map should convert to JSON");

    assert_eq!(
        converted["alpha"]
            .as_str()
            .expect("converted JSON should contain alpha")
            .as_ptr(),
        source_pointer,
    );
}

/// Verifies consuming structured conversions delegate non-identity sources to
/// the shared borrowed conversion path.
#[test]
#[cfg(feature = "json")]
fn test_data_converter_consuming_structured_non_identity_sources() {
    let json = DataConverter::from(String::from(r#"{"key":"value"}"#))
        .into_target::<serde_json::Value>()
        .expect("owned JSON text should convert through the borrowed path");
    assert_eq!(json["key"], "value");

    let map = DataConverter::from(String::from(r#"{"key":"value"}"#))
        .into_target::<HashMap<String, String>>()
        .expect("owned map text should convert through the borrowed path");
    assert_eq!(map.get("key").map(String::as_str), Some("value"));
}

/// Test URL conversion behavior.
#[test]
#[cfg(feature = "url")]
fn test_data_converter_url_conversions() {
    let url: Url = DataConverter::from("https://example.com/path")
        .to()
        .expect("URL string should parse");
    assert_eq!(url.as_str(), "https://example.com/path");

    let direct_url: Url = DataConverter::from(&url).to().expect("URL should convert to URL");
    assert_eq!(direct_url, url);

    assert!(matches!(
        DataConverter::from("not a url").to::<Url>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::InvalidValue
    ));
    assert!(matches!(
        DataConverter::Unset(DataType::Url).to::<Url>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Missing
    ));
    assert!(matches!(
        DataConverter::from(1i32).to::<Url>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Unsupported
    ));
}

/// Test JSON conversion behavior.
#[test]
#[cfg(feature = "json")]
fn test_data_converter_json_conversions() {
    let json: serde_json::Value = DataConverter::from(r#"{"answer":42}"#)
        .to()
        .expect("JSON string should parse");
    assert_eq!(json["answer"], 42);

    let direct_json: serde_json::Value = DataConverter::from(&json).to().expect("JSON should convert to JSON");
    assert_eq!(direct_json["answer"], 42);

    let mut map = HashMap::new();
    map.insert("answer".to_string(), "42".to_string());
    let json: serde_json::Value = DataConverter::from(&map)
        .to()
        .expect("string map should convert to JSON object");
    assert_eq!(json["answer"], "42");

    let text: String = DataConverter::from(json)
        .to()
        .expect("JSON value should serialize to string");
    assert_eq!(text, r#"{"answer":"42"}"#);

    assert!(matches!(
        DataConverter::from("{").to::<serde_json::Value>(),
        Err(conversion_error) if matches!(conversion_error.reason(), Some(InvalidValueReason::Deserialization {
                format: DataFormat::Json,
            })
    )));
    assert!(matches!(
        DataConverter::Unset(DataType::Json).to::<serde_json::Value>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Missing
    ));
    assert!(matches!(
        DataConverter::from(1i32).to::<serde_json::Value>(),
        Err(conversion_error) if conversion_error.kind() == DataConversionErrorKind::Unsupported
    ));
}
