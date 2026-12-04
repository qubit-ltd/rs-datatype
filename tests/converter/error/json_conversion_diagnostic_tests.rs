// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================

#![cfg(feature = "json")]

use std::collections::HashMap;
use std::error::Error;

use qubit_datatype::AdmittedConversion;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionPolicy;
use qubit_datatype::ConversionResource;
use qubit_datatype::DataConversionError;
use qubit_datatype::DataConversionErrorKind;
use qubit_datatype::DataConversionTarget;
use qubit_datatype::DataConverter;
use qubit_datatype::DataFormat;
use qubit_datatype::DataListConversionError;
use qubit_datatype::DataType;
use qubit_datatype::DataTypeOf;
use qubit_datatype::InvalidValueReason;
use qubit_datatype::JsonConversionErrorCategory;
use qubit_datatype::StringConversionPolicy;
use qubit_datatype::StructuredConversionLimits;
use serde::Deserialize;
use serde::Deserializer;
use serde::de::Error as DeError;
use serde_json::Value;

#[test]
fn test_json_conversion_diagnostic_reports_syntax_location() {
    let error = DataConverter::from("{\n@}")
        .to::<Value>()
        .expect_err("an object member cannot start with @");
    let diagnostic = error.json_diagnostic().expect("syntax location retained");
    assert_eq!(diagnostic.category(), JsonConversionErrorCategory::InvalidJson);
    assert_eq!(diagnostic.line(), Some(2));
    assert_eq!(diagnostic.column(), Some(1));
    assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
    assert_eq!(error.from_type(), Some(DataType::String));
    assert_eq!(error.to_type(), DataType::Json);
    assert_eq!(
        error.reason(),
        Some(&InvalidValueReason::Deserialization {
            format: DataFormat::Json
        })
    );
    let legacy = DataConversionError::invalid(
        DataType::String,
        DataType::Json,
        InvalidValueReason::Deserialization {
            format: DataFormat::Json,
        },
    );
    assert_eq!(error, legacy, "diagnostics must not alter legacy error equality");
    assert_eq!(error.clone().json_diagnostic(), error.json_diagnostic());
}

#[test]
fn test_json_conversion_diagnostic_distinguishes_numeric_range() {
    for input in ["-9223372036854775809", "18446744073709551616", "1e400"] {
        let error = DataConverter::from(input)
            .to::<Value>()
            .expect_err("the number exceeds the strict JSON numeric domain");
        let diagnostic = error.json_diagnostic().expect("range diagnostic retained");
        assert_eq!(diagnostic.category(), JsonConversionErrorCategory::NumberOutOfRange);
        assert!(diagnostic.line().is_some());
        assert!(diagnostic.column().is_some());
        assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
        assert_eq!(
            error.reason(),
            Some(&InvalidValueReason::Deserialization {
                format: DataFormat::Json
            })
        );
    }

    for input in ["-9223372036854775808", "18446744073709551615"] {
        assert!(DataConverter::from(input).to::<Value>().is_ok(), "{input} is in range");
    }

    let syntax = DataConverter::from("1e+")
        .to::<Value>()
        .expect_err("malformed exponent is syntax failure");
    assert_eq!(
        syntax.json_diagnostic().unwrap().category(),
        JsonConversionErrorCategory::InvalidJson
    );
}

#[test]
fn test_materialized_out_of_range_number_keeps_identity_but_not_text_encoding() {
    let Ok(value) = serde_json::from_str::<Value>("1e400") else {
        return;
    };
    let identity = DataConverter::from(&value)
        .to::<Value>()
        .expect("materialized JSON identity conversion preserves the number");
    assert_eq!(identity, value);
    let error = DataConverter::from(&value)
        .to::<String>()
        .expect_err("text encoding enforces the strict finite numeric domain");
    assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
    assert_eq!(
        error.reason(),
        Some(&InvalidValueReason::Serialization {
            format: DataFormat::Json
        })
    );
}

#[test]
fn test_json_conversion_diagnostic_counts_syntax_columns_as_characters() {
    let error = DataConverter::from(r#"{"字":0,@}"#)
        .to::<Value>()
        .expect_err("syntax must fail after the multibyte key");
    let diagnostic = error.json_diagnostic().expect("diagnostic retained");
    assert_eq!(diagnostic.category(), JsonConversionErrorCategory::InvalidJson);
    assert_eq!(diagnostic.line(), Some(1));
    assert_eq!(diagnostic.column(), Some(8));
}

#[test]
fn test_json_conversion_diagnostic_counts_number_range_columns_as_characters() {
    let error = DataConverter::from(r#"{"字":18446744073709551616}"#)
        .to::<Value>()
        .expect_err("the integer exceeds the strict u64 domain");
    let diagnostic = error.json_diagnostic().expect("range diagnostic retained");
    assert_eq!(diagnostic.category(), JsonConversionErrorCategory::NumberOutOfRange);
    assert_eq!(diagnostic.line(), Some(1));
    assert_eq!(diagnostic.column(), Some(6));
}

#[test]
fn test_json_conversion_diagnostic_follows_normalized_text() {
    let policy = ConversionPolicy::builder()
        .string_policy(StringConversionPolicy::builder().trim(true).build())
        .build();
    let error = DataConverter::from("\n  {\n@}\n")
        .to_with::<Value>(&policy, &ConversionLimits::default())
        .expect_err("normalized JSON remains invalid");
    let diagnostic = error.json_diagnostic().expect("diagnostic retained");
    assert_eq!(diagnostic.line(), Some(2));
    assert_eq!(diagnostic.column(), Some(1));
}

#[test]
fn test_json_conversion_diagnostic_reports_deserialize_byte_columns() {
    let error = DataConverter::from(r#"{"字":1}"#)
        .to::<HashMap<String, String>>()
        .expect_err("number cannot be materialized as String");
    let diagnostic = error.json_diagnostic().expect("diagnostic retained");
    assert_eq!(diagnostic.category(), JsonConversionErrorCategory::Deserialize);
    assert_eq!(diagnostic.line(), Some(1));
    assert_eq!(diagnostic.column(), Some(8));
    assert_eq!(error.to_type(), DataType::StringMap);
}

#[derive(Debug)]
struct DecodedJson {
    _value: Value,
}

impl DataTypeOf for DecodedJson {
    const DATA_TYPE: DataType = DataType::Json;
}

impl DataConversionTarget for DecodedJson {
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        let source = input.source().clone();
        match source {
            DataConverter::String(value) => input.decode_json(value.as_bytes()).map(|_value| Self { _value }),
            _ => Err(input.unsupported()),
        }
    }
}

#[test]
fn test_json_conversion_diagnostic_preserves_custom_target_input_location() {
    let error = DataConverter::from("{\n@}")
        .to::<DecodedJson>()
        .expect_err("custom target JSON decoder rejects malformed input");
    let diagnostic = error.json_diagnostic().expect("diagnostic retained");
    assert_eq!(diagnostic.category(), JsonConversionErrorCategory::InvalidJson);
    assert_eq!((diagnostic.line(), diagnostic.column()), (Some(2), Some(1)));
}

#[test]
fn test_json_conversion_diagnostic_preserves_list_error() {
    let error = DataConverter::from("{\n@}").to::<Value>().expect_err("invalid JSON");
    let list_error = DataListConversionError::new(2, error);
    assert_eq!(list_error.source_index(), 2);
    assert_eq!(
        list_error.conversion_error().json_diagnostic().unwrap().category(),
        JsonConversionErrorCategory::InvalidJson
    );
}

#[test]
fn test_json_conversion_diagnostic_retains_no_secret() {
    let error = DataConverter::from(r#"{"TOP_SECRET_KEY":"TOP_SECRET_VALUE",@}"#)
        .to::<Value>()
        .expect_err("malformed JSON");
    let markers = ["TOP_SECRET_KEY", "TOP_SECRET_VALUE"];
    for marker in markers {
        assert!(!error.to_string().contains(marker));
        assert!(!format!("{error:?}").contains(marker));
    }
    let mut source = Error::source(&error);
    while let Some(current) = source {
        for marker in markers {
            assert!(!current.to_string().contains(marker));
            assert!(!format!("{current:?}").contains(marker));
        }
        source = current.source();
    }
}

#[test]
fn test_json_conversion_diagnostic_keeps_budget_error_classification() {
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_depth(0).build())
        .build();
    let error = DataConverter::from("0")
        .to_with::<Value>(&ConversionPolicy::default(), &limits)
        .expect_err("depth zero rejects structured JSON decode");
    assert_eq!(error.kind(), DataConversionErrorKind::LimitExceeded);
    assert_eq!(error.resource(), Some(ConversionResource::StructuredDepth));
    assert_eq!(error.json_diagnostic(), None);
}

#[test]
fn test_json_conversion_diagnostic_preserves_unknown_location() {
    let error = DataConverter::from("0").to::<Refuses>().unwrap_err();
    let diagnostic = error.json_diagnostic().expect("category retained");
    assert_eq!(diagnostic.category(), JsonConversionErrorCategory::Deserialize);
    assert_eq!(diagnostic.line(), None);
    assert_eq!(diagnostic.column(), None);
}

#[derive(Debug)]
struct Refuses;

impl<'de> Deserialize<'de> for Refuses {
    fn deserialize<D>(_: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Err(DeError::custom("safe failure"))
    }
}

impl DataTypeOf for Refuses {
    const DATA_TYPE: DataType = DataType::Json;
}

impl DataConversionTarget for Refuses {
    fn convert(mut input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        input.decode_json(b"0")
    }
}

#[test]
fn test_json_conversion_diagnostic_does_not_change_legacy_display_or_equality() {
    let first = DataConverter::from("{\n@}").to::<Value>().unwrap_err();
    let second = DataConverter::from("{").to::<Value>().unwrap_err();
    assert_eq!(first, second);
    assert_ne!(first.json_diagnostic(), second.json_diagnostic());
    assert_eq!(
        first.to_string(),
        "Invalid conversion from string to json: json deserialization failed"
    );
}
