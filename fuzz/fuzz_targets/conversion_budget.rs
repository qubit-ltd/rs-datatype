// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Fuzzes bounded conversion outcomes and input-driven string-map budgets.

#![no_main]

use std::collections::BTreeMap;
use std::collections::HashMap;

use libfuzzer_sys::fuzz_target;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionOperationLimits;
use qubit_datatype::ConversionPolicy;
use qubit_datatype::ConversionResource;
use qubit_datatype::ConversionSession;
use qubit_datatype::DataConversionError;
use qubit_datatype::DataConversionErrorKind;
use qubit_datatype::DataConverter;

/// Bounds the fuzzer-controlled source and the derived output budget.
const MAX_INPUT_SIZE: usize = 4 * 1024;

fuzz_target!(|data: &[u8]| {
    if data.len() > MAX_INPUT_SIZE {
        return;
    }

    let output_limit = data.get(2).map_or(0, |value| u64::from(*value));
    let policy = ConversionPolicy::strict();
    let limits = output_limits(output_limit);

    let number = i128::from_le_bytes(padded_bytes::<16>(data));
    assert_borrowed_and_owned_number(number, &policy, &limits, output_limit);
    let text = String::from_utf8_lossy(data);
    assert_borrowed_and_owned_text(text.as_ref(), &policy, &limits, output_limit);

    let map = input_driven_map(data);
    match data.get(1).copied().unwrap_or_default() % 2 {
        0 => assert_borrowed_and_owned_map(&map, &policy, output_limit),
        _ => assert_map_structured_rejection(&map, &policy),
    }
});

/// Pads arbitrary bytes into a fixed-width little-endian integer.
fn padded_bytes<const N: usize>(data: &[u8]) -> [u8; N] {
    let mut result = [0_u8; N];
    let length = data.len().min(N);
    result[..length].copy_from_slice(&data[..length]);
    result
}

/// Builds a bounded map whose count and Unicode or escaped content come from
/// the fuzz input.
fn input_driven_map(data: &[u8]) -> HashMap<String, String> {
    let count = usize::from(data.first().copied().unwrap_or_default() % 24) + 1;
    let mut cursor = 3;
    (0..count)
        .map(|index| {
            let key_piece = fuzz_fragment(data, &mut cursor);
            let value_piece = fuzz_fragment(data, &mut cursor);
            (
                format!("key-{index:02}-{key_piece}"),
                format!("value-{value_piece}"),
            )
        })
        .collect()
}

/// Selects a short Unicode or escaped fragment from the input.
fn fuzz_fragment(data: &[u8], cursor: &mut usize) -> &'static str {
    const FRAGMENTS: [&str; 8] = ["a", "é", "雪", "\\\"", "\\n", "🙂", "0", "z"];
    let byte = data.get(*cursor).copied().unwrap_or_default();
    *cursor = (*cursor).saturating_add(1);
    FRAGMENTS[usize::from(byte) % FRAGMENTS.len()]
}

fn output_limits(limit: u64) -> ConversionLimits {
    ConversionLimits::builder()
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_output_bytes(limit)
                .build(),
        )
        .build()
}

/// Compares borrowed and owned integer output with an independent reference.
fn assert_borrowed_and_owned_number(
    number: i128,
    policy: &ConversionPolicy,
    limits: &ConversionLimits,
    limit: u64,
) {
    let expected = number.to_string();
    let mut borrowed_session = ConversionSession::new(policy, limits);
    let borrowed_result = DataConverter::from(number).to_in::<String>(&mut borrowed_session);
    assert_budget_result(&borrowed_result, &borrowed_session, limit);
    assert_expected_output(&borrowed_result, &expected, limit, true);
    let mut owned_session = ConversionSession::new(policy, limits);
    let owned_result = DataConverter::from(number).into_target_in::<String>(&mut owned_session);
    assert_budget_result(&owned_result, &owned_session, limit);
    assert_expected_output(&owned_result, &expected, limit, true);
    assert_equivalent_results(&borrowed_result, &owned_result);
}

/// Compares borrowed and owned unchanged text with an independent reference.
fn assert_borrowed_and_owned_text(
    text: &str,
    policy: &ConversionPolicy,
    limits: &ConversionLimits,
    limit: u64,
) {
    let mut borrowed_session = ConversionSession::new(policy, limits);
    let borrowed_result = DataConverter::from(text).to_in::<String>(&mut borrowed_session);
    assert_budget_result(&borrowed_result, &borrowed_session, limit);
    assert_expected_output(&borrowed_result, text, limit, true);
    let mut owned_session = ConversionSession::new(policy, limits);
    let owned_result =
        DataConverter::from(text.to_owned()).into_target_in::<String>(&mut owned_session);
    assert_budget_result(&owned_result, &owned_session, limit);
    assert_expected_output(&owned_result, text, limit, true);
    assert_equivalent_results(&borrowed_result, &owned_result);
}

/// Compares one input-selected output-budget scenario with ordered JSON.
fn assert_borrowed_and_owned_map(
    map: &HashMap<String, String>,
    policy: &ConversionPolicy,
    limit: u64,
) {
    let ordered = map.iter().collect::<BTreeMap<_, _>>();
    let expected = serde_json::to_string(&ordered).expect("bounded string maps serialize as JSON");
    let limits = output_limits(limit);
    let mut borrowed_session = ConversionSession::new(policy, &limits);
    let borrowed_result = DataConverter::from(map).to_in::<String>(&mut borrowed_session);
    assert_budget_result(&borrowed_result, &borrowed_session, limit);
    assert_expected_output(&borrowed_result, &expected, limit, false);
    let mut owned_session = ConversionSession::new(policy, &limits);
    let owned_result =
        DataConverter::from(map.clone()).into_target_in::<String>(&mut owned_session);
    assert_budget_result(&owned_result, &owned_session, limit);
    assert_expected_output(&owned_result, &expected, limit, false);
    assert_equivalent_results(&borrowed_result, &owned_result);
}

/// Checks an input-selected late structured-payload rejection and rollback.
fn assert_map_structured_rejection(map: &HashMap<String, String>, policy: &ConversionPolicy) {
    let ordered = map.iter().collect::<BTreeMap<_, _>>();
    let admitted_payload = ordered
        .iter()
        .take(ordered.len().saturating_sub(1))
        .map(|(key, value)| key.len() + value.len())
        .sum::<usize>();
    let limits = ConversionLimits::builder()
        .operation_limits(
            ConversionOperationLimits::builder()
                .max_structured_payload_bytes(admitted_payload as u64)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(policy, &limits);
    let error = DataConverter::from(map)
        .to_in::<HashMap<String, String>>(&mut session)
        .expect_err("the input-selected payload budget rejects a later canonical entry");
    assert_eq!(
        error.resource(),
        Some(ConversionResource::StructuredPayloadBytes)
    );
    assert_eq!(session.structured_nodes_used(), 0);
    assert_eq!(session.structured_payload_bytes_used(), 0);
}

/// Checks successful content and, when exact, admission by expected byte
/// length.
fn assert_expected_output(
    result: &Result<String, DataConversionError>,
    expected: &str,
    limit: u64,
    exact_admission: bool,
) {
    if let Ok(actual) = result {
        assert_eq!(actual, expected);
    }
    if exact_admission {
        let length = u64::try_from(expected.len()).expect("bounded fuzz output fits u64");
        assert_eq!(result.is_ok(), length <= limit);
    }
}

/// Checks that both conversion modes have the same public outcome class.
fn assert_equivalent_results(
    borrowed: &Result<String, DataConversionError>,
    owned: &Result<String, DataConversionError>,
) {
    match (borrowed, owned) {
        (Ok(left), Ok(right)) => assert_eq!(left, right),
        (Err(left), Err(right)) => {
            assert_eq!(left.kind(), right.kind());
            assert_eq!(left.from_type(), right.from_type());
            assert_eq!(left.to_type(), right.to_type());
            assert_eq!(left.resource(), right.resource());
            assert_eq!(left.requested(), right.requested());
            assert_eq!(left.remaining(), right.remaining());
            assert_eq!(left.used(), right.used());
        }
        _ => panic!("borrowed and owned conversion outcomes diverged"),
    }
}

/// Checks one conversion result against its independent output-budget session.
fn assert_budget_result(
    result: &Result<String, DataConversionError>,
    session: &ConversionSession<'_>,
    limit: u64,
) {
    match result {
        Ok(text) => {
            let length = u64::try_from(text.len()).expect("bounded fuzz output fits u64");
            assert!(length <= limit);
            assert_eq!(session.output_bytes_used(), length);
        }
        Err(error) => {
            assert_eq!(session.output_bytes_used(), 0);
            assert_eq!(error.kind(), DataConversionErrorKind::LimitExceeded);
            assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
            assert_eq!(error.configured_limit(), Some(limit));
            let used = error.used().expect("cumulative usage is present");
            let remaining = error.remaining().expect("remaining budget is present");
            let requested = error.requested().expect("rejected request is present");
            assert!(used <= limit);
            assert_eq!(remaining, limit - used);
            assert!(requested > remaining);
        }
    }
}
