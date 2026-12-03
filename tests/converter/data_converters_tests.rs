// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! # DataConverters Unit Tests
//!
//! Tests for reusable batch data conversion behavior.

use std::cell::Cell;
use std::error::Error;
use std::thread_local;

use qubit_datatype::AdmittedConversion;
use qubit_datatype::DataConversionTarget;
use qubit_datatype::DataType;
use qubit_datatype::DataTypeOf;
use qubit_datatype::converter::BlankStringPolicy;
use qubit_datatype::converter::ConversionLimits;
use qubit_datatype::converter::ConversionOperationLimits;
use qubit_datatype::converter::ConversionPolicy;
use qubit_datatype::converter::ConversionResource;
use qubit_datatype::converter::ConversionSession;
use qubit_datatype::converter::DataConversionError;
use qubit_datatype::converter::DataConverters;
use qubit_datatype::converter::InvalidValueReason;
use qubit_datatype::converter::StringConversionPolicy;

use super::internal::InflatedSizeHintIterator;

/// Verifies batch conversion does not allocate from an untrusted size hint.
#[test]
fn test_data_converters_ignore_inflated_size_hint() {
    let converted = DataConverters::from_iterator(InflatedSizeHintIterator::new("42"))
        .to_vec::<u16>()
        .expect("actual iterator elements should determine allocation");

    assert_eq!(converted, vec![42]);
}

/// Verifies trusted capacity remains an allocation hint for oversized ZST sources.
#[test]
fn test_trusted_batch_capacity_overflow_is_a_hint() {
    thread_local! {
        static CONVERSIONS: Cell<usize> = const { Cell::new(0) };
    }

    #[derive(Clone)]
    struct CountedSource;

    impl<'a> From<CountedSource> for qubit_datatype::converter::DataConverter<'a> {
        fn from(_: CountedSource) -> Self {
            CONVERSIONS.with(|count| {
                let index = count.get();
                count.set(index + 1);
                if index == 0 {
                    Self::from(1u8)
                } else {
                    Self::from("invalid")
                }
            })
        }
    }

    impl<'a> From<&'a CountedSource> for qubit_datatype::converter::DataConverter<'a> {
        fn from(_: &'a CountedSource) -> Self {
            CONVERSIONS.with(|count| {
                let index = count.get();
                count.set(index + 1);
                if index == 0 {
                    Self::from(1u8)
                } else {
                    Self::from("invalid")
                }
            })
        }
    }

    type BatchResult = Result<Vec<u8>, qubit_datatype::DataListConversionError>;
    let run = |convert: &dyn Fn(&mut ConversionSession<'_>) -> BatchResult| {
        CONVERSIONS.with(|count| count.set(0));
        let policy = ConversionPolicy::default();
        let limits = ConversionLimits::builder()
            .operation_limits(
                ConversionOperationLimits::builder()
                    .max_items(u64::MAX)
                    .build(),
            )
            .build();
        let mut session = ConversionSession::new(&policy, &limits);
        let error = convert(&mut session).expect_err("second source conversion must fail");
        assert_eq!(error.source_index(), 1);
        CONVERSIONS.with(|count| assert_eq!(count.get(), 2));
    };
    let source_len = isize::MAX as usize + 1;

    let make_values = || {
        let mut values = Vec::<CountedSource>::new();
        // SAFETY: CountedSource is a zero-sized type with no drop glue, so every
        // length is valid and no allocation or initialized element is required.
        unsafe { values.set_len(source_len) };
        values
    };

    run(&|session| DataConverters::from(make_values()).to_vec_in(session));

    let values = make_values();
    run(&|session| DataConverters::from(&values).to_vec_in(session));
    run(&|session| DataConverters::from(values.as_slice()).to_vec_in(session));
}

/// Test batch conversion from a borrowed vector without moving the source.
#[test]
fn test_data_converters_from_borrowed_vec_converts_all_values() {
    let values = vec!["8080".to_string(), "9090".to_string()];

    let ports: Vec<u16> = DataConverters::from(&values)
        .to_vec()
        .expect("borrowed string vector should convert to u16 vector");

    assert_eq!(ports, vec![8080, 9090]);
    assert_eq!(values, vec!["8080".to_string(), "9090".to_string()]);
}

/// Test batch conversion from a borrowed slice.
#[test]
fn test_data_converters_from_slice_converts_all_values() {
    let values = ["1".to_string(), "2".to_string(), "3".to_string()];

    let converted: Vec<u16> = DataConverters::from(values.as_slice())
        .to_vec()
        .expect("string slice should convert to u16 vector");

    assert_eq!(converted, vec![1, 2, 3]);
}

/// Verifies borrowed slices reserve their exact, trusted source length.
#[test]
fn test_data_converters_from_slice_reserves_exact_source_length() {
    let values = ["1".to_string(), "2".to_string(), "3".to_string()];

    let converted: Vec<u16> = DataConverters::from(values.as_slice())
        .to_vec()
        .expect("string slice should convert to u16 vector");

    assert_eq!(converted.capacity(), values.len());
}

/// Test batch conversion from an owned vector.
#[test]
fn test_data_converters_from_owned_vec_converts_all_values() {
    let values = vec!["1".to_string(), "2".to_string(), "3".to_string()];

    let converted: Vec<u16> = DataConverters::from(values)
        .to_vec()
        .expect("owned string vector should convert to u16 vector");

    assert_eq!(converted, vec![1, 2, 3]);
}

/// Verifies owned vectors reserve their exact, trusted source length.
#[test]
fn test_data_converters_from_owned_vec_reserves_exact_source_length() {
    let values = vec!["1", "2", "3"];
    let expected_capacity = values.len();

    let converted: Vec<u16> = DataConverters::from(values)
        .to_vec()
        .expect("owned string vector should convert to u16 vector");

    assert_eq!(converted.capacity(), expected_capacity);
}

/// Verifies owned identity batch conversion reuses each String allocation.
#[test]
fn test_data_converters_owned_string_identity_reuses_storage() {
    let values = vec![String::from("first payload"), String::from("second payload")];
    let pointers = values.iter().map(|value| value.as_ptr()).collect::<Vec<_>>();

    let converted = DataConverters::from(values)
        .to_vec::<String>()
        .expect("owned String batch identity conversion should succeed");
    let converted_pointers = converted.iter().map(|value| value.as_ptr()).collect::<Vec<_>>();

    assert_eq!(converted_pointers, pointers);
}

/// Test conversion from an owned vector containing borrowed string slices.
#[test]
fn test_data_converters_from_owned_vec_of_borrowed_values() {
    let first = String::from("1");
    let second = String::from("2");
    let values = vec![first.as_str(), second.as_str()];

    let converted: Vec<u16> = DataConverters::from(values)
        .to_vec()
        .expect("owned iterator of borrowed values should retain its lifetime");

    assert_eq!(converted, vec![1, 2]);
}

/// Test batch conversion from an iterator.
#[test]
fn test_data_converters_from_iterator_converts_all_values() {
    let values = ["1", "2", "3"];

    let converted: Vec<u16> = DataConverters::from_iterator(values.iter().copied())
        .to_vec()
        .expect("string iterator should convert to u16 vector");

    assert_eq!(converted, vec![1, 2, 3]);
}

/// Test configurable batch conversion.
#[test]
fn test_data_converters_to_vec_with_applies_options() {
    let options = ConversionPolicy::builder()
        .string_policy(
            StringConversionPolicy::builder()
                .trim(true)
                .blank_string_policy(BlankStringPolicy::Reject)
                .build(),
        )
        .build();

    let ports: Vec<u16> = DataConverters::from(vec![" 8080 ".to_string(), " 8081 ".to_string()])
        .to_vec_with(&options, ConversionLimits::default_ref())
        .expect("trimmed string values should parse into ports");

    assert_eq!(ports, vec![8080, 8081]);
}

#[test]
fn test_data_converters_to_vec_in_enforces_session_item_budget() {
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_items(2).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    let error = DataConverters::from_iterator(["1", "2", "3"].into_iter())
        .to_vec_in::<u16>(&mut session)
        .expect_err("the third item must exceed the shared budget");
    assert_eq!(error.source_index(), 2);
    assert_eq!(error.conversion_error().resource(), Some(ConversionResource::Items),);
}

/// Verifies fail-fast iteration, result cleanup, and retained session charges.
#[test]
fn test_data_converters_stops_and_drops_results_on_conversion_error() {
    thread_local! {
        static DROPPED: Cell<usize> = const { Cell::new(0) };
    }

    #[derive(Debug)]
    struct Tracked;

    impl DataTypeOf for Tracked {
        const DATA_TYPE: DataType = DataType::UInt16;
    }

    impl DataConversionTarget for Tracked {
        fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
            input.convert::<u16>().map(|_| Self)
        }
    }

    impl Drop for Tracked {
        fn drop(&mut self) {
            DROPPED.with(|count| count.set(count.get() + 1));
        }
    }

    DROPPED.with(|count| count.set(0));
    let pulled = Cell::new(0);
    let inputs = ["1", "bad", "3"].into_iter().inspect(|_| pulled.set(pulled.get() + 1));
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::default();
    let mut session = ConversionSession::new(&policy, &limits);

    let error = DataConverters::from_iterator(inputs)
        .to_vec_in::<Tracked>(&mut session)
        .expect_err("the second item should fail");

    assert_eq!(error.source_index(), 1);
    assert_eq!(
        error.conversion_error(),
        &DataConversionError::invalid(
            DataType::String,
            DataType::UInt16,
            InvalidValueReason::InvalidSyntax { expected: "integer" },
        ),
    );
    assert_eq!(pulled.get(), 2);
    assert_eq!(DROPPED.with(Cell::get), 1);
    assert_eq!(session.items_used(), 2);
    assert_eq!(session.input_bytes_used(), 4);
}

/// Test first-value conversion from a borrowed vector.
#[test]
fn test_data_converters_to_first_converts_first_value() {
    let values = vec!["42".to_string(), "100".to_string()];

    let first: u16 = DataConverters::from(&values)
        .to_first()
        .expect("first string should convert to u16");

    assert_eq!(first, 42);
}

/// Test empty batch conversion behavior.
#[test]
fn test_data_converters_empty_sources() {
    let values: Vec<String> = Vec::new();

    let converted: Vec<u16> = DataConverters::from(&values)
        .to_vec()
        .expect("empty batch should convert to empty vector");
    assert!(converted.is_empty());

    assert!(matches!(
        DataConverters::from(&values).to_first::<u16>(),
        Err(ref error)
            if error == &DataConversionError::empty_collection(DataType::UInt16)
    ));
}

/// Test that batch conversion errors preserve the failing element index.
#[test]
fn test_data_converters_error_contains_failing_index() {
    let values = vec!["1".to_string(), "bad".to_string(), "3".to_string()];

    let error = DataConverters::from(&values)
        .to_vec::<u16>()
        .expect_err("invalid second element should fail conversion");

    assert_eq!(error.source_index(), 1);
    assert_eq!(
        error.conversion_error(),
        &DataConversionError::invalid(
            DataType::String,
            DataType::UInt16,
            InvalidValueReason::InvalidSyntax { expected: "integer" },
        ),
    );
    assert!(
        error.to_string().contains("source index 1"),
        "display should include failing index: {error}"
    );
    assert!(
        Error::source(&error).is_some(),
        "error source should expose the underlying conversion error"
    );
}

/// Test length helpers for exact-size sources.
#[test]
fn test_data_converters_len_and_is_empty() {
    let values = vec![1u8, 2, 3];
    let converters = DataConverters::from(&values);

    assert_eq!(converters.len(), 3);
    assert!(!converters.is_empty());

    let empty: Vec<u8> = Vec::new();
    let converters = DataConverters::from(&empty);

    assert_eq!(converters.len(), 0);
    assert!(converters.is_empty());
}
