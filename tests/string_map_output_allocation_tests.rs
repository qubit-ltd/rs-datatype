// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================

#![cfg(all(feature = "converter", feature = "json"))]

use std::alloc::GlobalAlloc;
use std::alloc::Layout;
use std::alloc::System;
use std::cell::Cell;
use std::collections::HashMap;

use qubit_datatype::AdmittedConversion;
use qubit_datatype::ConversionLimits;
use qubit_datatype::ConversionPolicy;
use qubit_datatype::ConversionResource;
use qubit_datatype::ConversionSession;
use qubit_datatype::DataConversionError;
use qubit_datatype::DataConversionTarget;
use qubit_datatype::DataConverter;
use qubit_datatype::DataType;
use qubit_datatype::DataTypeOf;
use qubit_datatype::StructuredConversionLimits;

#[derive(Debug)]
struct PanicStringMapTarget;

impl DataTypeOf for PanicStringMapTarget {
    const DATA_TYPE: DataType = DataType::StringMap;
}

impl DataConversionTarget for PanicStringMapTarget {
    fn convert(_: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        panic!("custom StringMap target must be rejected before conversion")
    }
}

struct CountingAllocator;

thread_local! {
    static LARGE_ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
    static MAX_ALLOCATION: Cell<Option<usize>> = const { Cell::new(None) };
    static LAST_MAX_ALLOCATION: Cell<usize> = const { Cell::new(0) };
    static MATCHING_ALLOCATION: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

fn record_allocation(size: usize) {
    let _ = LARGE_ALLOCATIONS.try_with(|count| {
        if let Some(current) = count.get() {
            count.set(Some(current.saturating_add(usize::from(size >= 4 * 1024))));
        }
    });
    let _ = MAX_ALLOCATION.try_with(|maximum| {
        if let Some(current) = maximum.get() {
            maximum.set(Some(current.max(size)));
        }
    });
    let _ = MATCHING_ALLOCATION.try_with(|matching| {
        if let Some((requested, count)) = matching.get() {
            matching.set(Some((requested, count.saturating_add(usize::from(size == requested)))));
        }
    });
}

// SAFETY: Every operation delegates to the system allocator with the same
// layout.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: The caller guarantees that `layout` is valid.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: The caller guarantees that `pointer` was allocated with `layout`.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: The caller guarantees that `layout` is valid.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation(new_size);
        // SAFETY: The caller guarantees that the pointer/layout pair is valid.
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

struct AllocationTracking {
    armed: bool,
}

impl AllocationTracking {
    fn start() -> Self {
        let _ = LARGE_ALLOCATIONS.try_with(|count| count.set(Some(0)));
        let _ = MAX_ALLOCATION.try_with(|maximum| maximum.set(Some(0)));
        let _ = MATCHING_ALLOCATION.try_with(|matching| matching.set(None));
        Self { armed: true }
    }

    fn start_matching(size: usize) -> Self {
        let tracking = Self::start();
        let _ = MATCHING_ALLOCATION.try_with(|matching| matching.set(Some((size, 0))));
        tracking
    }

    fn finish(mut self) -> usize {
        let count = LARGE_ALLOCATIONS
            .try_with(|count| count.replace(None).unwrap_or(0))
            .unwrap_or(0);
        let maximum = MAX_ALLOCATION
            .try_with(|maximum| maximum.replace(None).unwrap_or(0))
            .unwrap_or(0);
        let _ = MATCHING_ALLOCATION.try_with(|matching| matching.set(None));
        let _ = LAST_MAX_ALLOCATION.try_with(|last| last.set(maximum));
        self.armed = false;
        count
    }

    fn finish_matching(mut self) -> (usize, usize) {
        let large_allocations = LARGE_ALLOCATIONS
            .try_with(|count| count.replace(None).unwrap_or(0))
            .unwrap_or(0);
        let matching_allocations = MATCHING_ALLOCATION
            .try_with(|matching| matching.replace(None).map_or(0, |(_, count)| count))
            .unwrap_or(0);
        let maximum = MAX_ALLOCATION
            .try_with(|maximum| maximum.replace(None).unwrap_or(0))
            .unwrap_or(0);
        let _ = LAST_MAX_ALLOCATION.try_with(|last| last.set(maximum));
        self.armed = false;
        (large_allocations, matching_allocations)
    }
}

impl Drop for AllocationTracking {
    fn drop(&mut self) {
        if self.armed {
            let _ = LARGE_ALLOCATIONS.try_with(|count| count.set(None));
            let _ = MATCHING_ALLOCATION.try_with(|matching| matching.set(None));
        }
    }
}

fn assert_first_map_entry_rejection_is_small(size: usize, empty_key: bool, target: u8, mode: u8) {
    let source = (0..size)
        .map(|index| {
            let key = if empty_key && index == 0 {
                String::new()
            } else {
                format!("key-{index:05}")
            };
            (key, "value".to_owned())
        })
        .collect::<HashMap<_, _>>();
    let owned_source = source.clone();
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_map_entries(u64::MAX).build())
        .operation_limits(
            qubit_datatype::ConversionOperationLimits::builder()
                .max_structured_nodes(2)
                .max_structured_payload_bytes(u64::MAX)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &limits);

    let tracking = AllocationTracking::start();
    let error = if mode == 2 {
        match target {
            0 => DataConverter::from(owned_source)
                .into_target_in::<HashMap<String, String>>(&mut session)
                .unwrap_err(),
            1 => DataConverter::from(owned_source)
                .into_target_in::<serde_json::Value>(&mut session)
                .unwrap_err(),
            _ => DataConverter::from(owned_source)
                .into_target_in::<PanicStringMapTarget>(&mut session)
                .unwrap_err(),
        }
    } else if mode == 1 {
        match target {
            0 => DataConverter::from(&source)
                .into_target_in::<HashMap<String, String>>(&mut session)
                .unwrap_err(),
            1 => DataConverter::from(&source)
                .into_target_in::<serde_json::Value>(&mut session)
                .unwrap_err(),
            _ => DataConverter::from(&source)
                .into_target_in::<PanicStringMapTarget>(&mut session)
                .unwrap_err(),
        }
    } else {
        match target {
            0 => DataConverter::from(&source)
                .to_in::<HashMap<String, String>>(&mut session)
                .unwrap_err(),
            1 => DataConverter::from(&source)
                .to_in::<serde_json::Value>(&mut session)
                .unwrap_err(),
            _ => DataConverter::from(&source)
                .to_in::<PanicStringMapTarget>(&mut session)
                .unwrap_err(),
        }
    };
    let large_allocations = tracking.finish();

    assert_eq!(error.resource(), Some(ConversionResource::StructuredNodes));
    assert_eq!(error.remaining(), Some(0));
    assert_eq!(error.requested(), Some(1));
    assert_eq!(session.structured_nodes_used(), 0);
    assert_eq!(session.structured_payload_bytes_used(), 0);
    assert_eq!(large_allocations, 0, "unexpected structured replay allocation count");
}

#[test]
fn test_string_map_rejection_is_bounded_for_maximum_maps() {
    for size in [1_024, 65_536] {
        for target in 0..3 {
            for mode in 0..3 {
                assert_first_map_entry_rejection_is_small(size, false, target, mode);
                assert_first_map_entry_rejection_is_small(size, true, target, mode);
            }
        }
    }
}

#[test]
fn test_string_map_budget_rejection_keeps_canonical_suffix_priority() {
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .operation_limits(
            qubit_datatype::ConversionOperationLimits::builder()
                .max_structured_payload_bytes(56)
                .build(),
        )
        .build();

    for reverse in [false, true] {
        let indexes = if reverse {
            (0..10).rev().collect::<Vec<_>>()
        } else {
            (0..10).collect::<Vec<_>>()
        };
        let source = indexes
            .into_iter()
            .map(|index| (format!("key-{index:02}"), "v".to_owned()))
            .collect::<HashMap<_, _>>();
        let mut session = ConversionSession::new(&policy, &limits);
        let error = DataConverter::from(&source)
            .to_in::<HashMap<String, String>>(&mut session)
            .expect_err("the ninth canonical entry exceeds the payload budget");

        assert_eq!(error.resource(), Some(ConversionResource::StructuredPayloadBytes));
        assert_eq!(error.requested(), Some(6));
        assert_eq!(error.remaining(), Some(0));
        assert_eq!(session.structured_nodes_used(), 0);
        assert_eq!(session.structured_payload_bytes_used(), 0);
    }
}

fn assert_output_budget_rejection_is_bounded(size: usize, mode: u8) {
    let source = (0..size)
        .map(|index| (format!("key-{index:05}"), "value".to_owned()))
        .collect::<HashMap<_, _>>();
    let owned_source = source.clone();
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .operation_limits(
            qubit_datatype::ConversionOperationLimits::builder()
                .max_output_bytes(1)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    let tracking = AllocationTracking::start();
    let error = match mode {
        0 => DataConverter::from(&source)
            .to_in::<String>(&mut session)
            .expect_err("serialized map exceeds the one-byte output budget"),
        1 => DataConverter::from(&source)
            .into_target_in::<String>(&mut session)
            .expect_err("serialized map exceeds the one-byte output budget"),
        _ => DataConverter::from(owned_source)
            .into_target_in::<String>(&mut session)
            .expect_err("serialized map exceeds the one-byte output budget"),
    };
    let large_allocations = tracking.finish();

    assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
    assert_eq!(error.remaining(), Some(1));
    assert_eq!(error.requested(), Some(2));
    assert_eq!(session.output_bytes_used(), 0);
    assert_eq!(session.structured_nodes_used(), 0);
    assert_eq!(session.structured_payload_bytes_used(), 0);
    assert_eq!(large_allocations, 0, "unexpected allocation of at least 4 KiB");
}

#[test]
fn test_string_map_output_zero_and_one_byte_boundaries() {
    for (limit, requested) in [(0, 1), (1, 2)] {
        for mode in 0..3 {
            let source = (0..32)
                .map(|index| (format!("key-{index:02}"), "value".to_owned()))
                .collect::<HashMap<_, _>>();
            let owned_source = source.clone();
            let policy = ConversionPolicy::default();
            let limits = ConversionLimits::builder()
                .operation_limits(
                    qubit_datatype::ConversionOperationLimits::builder()
                        .max_output_bytes(limit)
                        .build(),
                )
                .build();
            let mut session = ConversionSession::new(&policy, &limits);
            let error = match mode {
                0 => DataConverter::from(&source).to_in::<String>(&mut session),
                1 => DataConverter::from(&source).into_target_in::<String>(&mut session),
                _ => DataConverter::from(owned_source).into_target_in::<String>(&mut session),
            }
            .expect_err("map serialization must fail at the output boundary");

            assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
            assert_eq!(error.remaining(), Some(limit));
            assert_eq!(error.requested(), Some(requested));
            assert_eq!(session.output_bytes_used(), 0);
            assert_eq!(session.structured_nodes_used(), 0);
            assert_eq!(session.structured_payload_bytes_used(), 0);
        }
    }
}

#[test]
fn test_string_map_output_failure_after_successful_output_rolls_back_structure() {
    for owned in [false, true] {
        let source = HashMap::from([("a".to_owned(), "b".to_owned())]);
        let owned_source = source.clone();
        let policy = ConversionPolicy::default();
        let limits = ConversionLimits::builder()
            .operation_limits(
                qubit_datatype::ConversionOperationLimits::builder()
                    .max_output_bytes(1)
                    .build(),
            )
            .build();
        let mut session = ConversionSession::new(&policy, &limits);
        assert_eq!(
            DataConverter::from("x").to_in::<String>(&mut session),
            Ok("x".to_owned())
        );
        let error = if owned {
            DataConverter::from(owned_source).into_target_in::<String>(&mut session)
        } else {
            DataConverter::from(&source).to_in::<String>(&mut session)
        }
        .expect_err("the previous successful output exhausted the session budget");

        assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
        assert_eq!(error.remaining(), Some(0));
        assert_eq!(error.requested(), Some(1));
        assert_eq!(session.output_bytes_used(), 1);
        assert_eq!(session.structured_nodes_used(), 0);
        assert_eq!(session.structured_payload_bytes_used(), 0);
    }
}

#[test]
fn test_string_map_output_keeps_canonical_order_after_eight_entries() {
    let source = (0..16)
        .rev()
        .map(|index| (format!("key-{index:02}"), format!("value-{index:02}")))
        .collect::<HashMap<_, _>>();
    let expected = format!(
        "{{{}}}",
        (0..16)
            .map(|index| format!("\"key-{index:02}\":\"value-{index:02}\""))
            .collect::<Vec<_>>()
            .join(",")
    );

    assert_eq!(DataConverter::from(&source).to::<String>(), Ok(expected));
}

#[test]
fn test_string_map_success_allocation_boundaries_use_only_needed_windows() {
    for size in [1, 7, 8, 9, 16, 17, 65_535, 65_536] {
        let source = (0..size)
            .rev()
            .map(|index| (format!("key-{index:05}-é\\\""), "value".to_owned()))
            .collect::<HashMap<_, _>>();
        let expected = format!(
            "{{{}}}",
            (0..size)
                .map(|index| format!("\"key-{index:05}-é\\\\\\\"\":\"value\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        let policy = ConversionPolicy::default();
        let limits = ConversionLimits::default();

        for mode in 0..3 {
            let owned_source = source.clone();
            let mut session = ConversionSession::new(&policy, &limits);
            let tracking = AllocationTracking::start();
            let output = match mode {
                0 => DataConverter::from(&source).to_in::<String>(&mut session),
                1 => DataConverter::from(&source).into_target_in::<String>(&mut session),
                _ => DataConverter::from(owned_source).into_target_in::<String>(&mut session),
            }
            .expect("the successful StringMap output fits default budgets");
            let serializer_allocations = tracking.finish();
            assert_eq!(output, expected, "size={size}, mode={mode}");
            assert_eq!(session.output_bytes_used(), expected.len() as u64);
            if size <= 17 {
                assert_eq!(serializer_allocations, 0, "small output buffer should stay below 4 KiB");
            }
        }

        for mode in 0..3 {
            let owned_source = source.clone();
            let mut session = ConversionSession::new(&policy, &limits);
            let sorting_buffer_size = if mode < 2 {
                size * std::mem::size_of::<(&String, &String)>()
            } else {
                usize::MAX
            };
            let tracking = AllocationTracking::start_matching(sorting_buffer_size);
            let output = match mode {
                0 => DataConverter::from(&source).to_in::<serde_json::Value>(&mut session),
                1 => DataConverter::from(&source).into_target_in::<serde_json::Value>(&mut session),
                _ => DataConverter::from(owned_source).into_target_in::<serde_json::Value>(&mut session),
            }
            .expect("the successful StringMap-to-JSON conversion fits default budgets");
            let (json_allocations, sorting_buffer_allocations) = tracking.finish_matching();
            assert_eq!(output.as_object().expect("map output is an object").len(), size);
            assert_eq!(session.structured_nodes_used(), (size as u64) + 1);
            assert_eq!(
                sorting_buffer_allocations,
                usize::from(mode < 2 && size > 8),
                "borrowed JSON materialization should allocate exactly one sort vector; size={size}, mode={mode}, request={sorting_buffer_size}, max={}",
                LAST_MAX_ALLOCATION.with(Cell::get)
            );
            if size <= 17 {
                assert_eq!(
                    json_allocations, 0,
                    "small JSON object should stay below 4 KiB; mode={mode}"
                );
            } else {
                assert!(json_allocations > 0, "large JSON output owns its entries; mode={mode}");
            }
        }
    }
}

#[test]
fn test_fixed_map_budget_regressions_cover_success_and_late_rejections() {
    let source = (0..24)
        .map(|index| (format!("key-{index:02}-é-\\\""), format!("v{index}")))
        .collect::<HashMap<_, _>>();
    let ordered = source.iter().collect::<std::collections::BTreeMap<_, _>>();
    let expected =
        serde_json::to_string(&ordered).expect("fixed string map serializes as JSON");
    let policy = ConversionPolicy::default();

    for limit in [0, 1, 8, 16, 22, 24, 32, 64, 128, expected.len() as u64] {
        let limits = ConversionLimits::builder()
            .operation_limits(
                qubit_datatype::ConversionOperationLimits::builder()
                    .max_output_bytes(limit)
                    .build(),
            )
            .build();
        let mut borrowed_session = ConversionSession::new(&policy, &limits);
        let borrowed = DataConverter::from(&source).to_in::<String>(&mut borrowed_session);
        let mut owned_session = ConversionSession::new(&policy, &limits);
        let owned =
            DataConverter::from(source.clone()).into_target_in::<String>(&mut owned_session);
        let success = match (borrowed, owned) {
            (Ok(borrowed), Ok(owned)) => {
                assert_eq!(borrowed, expected);
                assert_eq!(owned, expected);
                true
            }
            (Err(borrowed), Err(owned)) => {
                assert_eq!(
                    borrowed.resource(),
                    Some(ConversionResource::OutputBytes)
                );
                assert_eq!(borrowed.kind(), owned.kind());
                assert_eq!(borrowed.requested(), owned.requested());
                assert_eq!(borrowed.remaining(), owned.remaining());
                false
            }
            _ => panic!("borrowed and owned map budget outcomes diverged at limit {limit}"),
        };
        let expected_used = if success { expected.len() as u64 } else { 0 };
        assert_eq!(borrowed_session.output_bytes_used(), expected_used);
        assert_eq!(owned_session.output_bytes_used(), expected_used);
    }

    for admitted_entries in [8, 16, 22] {
        let admitted_payload = ordered
            .iter()
            .take(admitted_entries)
            .map(|(key, value)| key.len() + value.len())
            .sum::<usize>();
        let limits = ConversionLimits::builder()
            .operation_limits(
                qubit_datatype::ConversionOperationLimits::builder()
                    .max_structured_payload_bytes(admitted_payload as u64)
                    .build(),
            )
            .build();
        let mut session = ConversionSession::new(&policy, &limits);
        let error = DataConverter::from(&source)
            .to_in::<HashMap<String, String>>(&mut session)
            .expect_err("the next canonical map entry exceeds the payload budget");
        assert_eq!(
            error.resource(),
            Some(ConversionResource::StructuredPayloadBytes)
        );
        assert_eq!(session.structured_nodes_used(), 0);
        assert_eq!(session.structured_payload_bytes_used(), 0);
    }
}

#[test]
fn test_string_map_output_budget_rejection_is_bounded_for_small_and_large_maps() {
    for size in [128, 16_384] {
        for mode in 0..3 {
            assert_output_budget_rejection_is_bounded(size, mode);
        }
    }
}

fn assert_large_map_is_rejected_without_large_allocation(limit: u64) {
    let source = (0..16_384)
        .map(|index| (format!("key-{index:05}"), "value".to_owned()))
        .collect::<HashMap<_, _>>();
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_map_entries(limit).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);
    let tracking = AllocationTracking::start();
    let error = DataConverter::from(&source)
        .to_in::<String>(&mut session)
        .expect_err("known map length exceeds entry limit");
    let large_allocations = tracking.finish();
    assert_eq!(error.resource(), Some(ConversionResource::MapEntries));
    assert_eq!(large_allocations, 0);
}

#[test]
fn test_string_map_output_rejects_large_map_at_zero_and_one_limit_before_large_allocation() {
    assert_large_map_is_rejected_without_large_allocation(0);
    assert_large_map_is_rejected_without_large_allocation(1);
}

#[test]
fn test_late_canonical_rejections_use_bounded_windows_for_large_maps() {
    let source = (0..65_536)
        .map(|index| (format!("key-{index:05}"), "x".to_owned()))
        .collect::<HashMap<_, _>>();
    let policy = ConversionPolicy::default();

    let node_limits = ConversionLimits::builder()
        .operation_limits(
            qubit_datatype::ConversionOperationLimits::builder()
                .max_structured_nodes(9)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &node_limits);
    let tracking = AllocationTracking::start();
    let error = DataConverter::from(&source)
        .to_in::<HashMap<String, String>>(&mut session)
        .expect_err("the ninth canonical value exceeds the node limit");
    let large_allocations = tracking.finish();
    assert_eq!(error.resource(), Some(ConversionResource::StructuredNodes));
    assert_eq!(error.requested(), Some(1));
    assert_eq!(error.remaining(), Some(0));
    assert_eq!(large_allocations, 0, "canonical replay allocated a full suffix");

    let payload_limits = ConversionLimits::builder()
        .operation_limits(
            qubit_datatype::ConversionOperationLimits::builder()
                .max_structured_payload_bytes(89)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &payload_limits);
    let tracking = AllocationTracking::start();
    let error = DataConverter::from(&source)
        .to_in::<HashMap<String, String>>(&mut session)
        .expect_err("the ninth canonical value exceeds the payload limit");
    let large_allocations = tracking.finish();
    assert_eq!(error.resource(), Some(ConversionResource::StructuredPayloadBytes));
    assert_eq!(error.requested(), Some(1));
    assert_eq!(error.remaining(), Some(0));
    assert_eq!(large_allocations, 0, "canonical replay allocated a full suffix");

    let output_limits = ConversionLimits::builder()
        .operation_limits(
            qubit_datatype::ConversionOperationLimits::builder()
                .max_output_bytes(128)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &output_limits);
    let tracking = AllocationTracking::start();
    let error = DataConverter::from(&source)
        .to_in::<String>(&mut session)
        .expect_err("the ninth canonical output entry exceeds the output limit");
    let large_allocations = tracking.finish();
    assert_eq!(error.resource(), Some(ConversionResource::OutputBytes));
    assert_eq!(error.requested(), Some(129));
    assert_eq!(error.remaining(), Some(128));
    assert_eq!(large_allocations, 0, "canonical serialization allocated a full suffix");
}

#[test]
fn test_large_string_map_output_is_canonical_when_the_limit_allows_success() {
    let source = (0..65_536)
        .rev()
        .map(|index| (format!("key-{index:05}"), "x".to_owned()))
        .collect::<HashMap<_, _>>();
    let expected = format!(
        "{{{}}}",
        (0..65_536)
            .map(|index| format!("\"key-{index:05}\":\"x\""))
            .collect::<Vec<_>>()
            .join(",")
    );
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::builder()
        .operation_limits(
            qubit_datatype::ConversionOperationLimits::builder()
                .max_output_bytes(u64::MAX)
                .build(),
        )
        .build();
    let mut session = ConversionSession::new(&policy, &limits);

    assert_eq!(DataConverter::from(&source).to_in::<String>(&mut session), Ok(expected));
}

#[test]
fn test_borrowed_sparse_string_map_materialization_ignores_spare_capacity() {
    let mut source = HashMap::with_capacity(65_536);
    source.insert("key".to_owned(), "value".to_owned());
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::default();

    let mut session = ConversionSession::new(&policy, &limits);
    let tracking = AllocationTracking::start();
    let copied = DataConverter::from(&source)
        .to_in::<HashMap<String, String>>(&mut session)
        .expect("the single populated entry is within default limits");
    let allocations = tracking.finish();
    assert_eq!(copied, source);
    assert_eq!(
        allocations,
        0,
        "sparse map copy allocated storage sized to its capacity; peak request {} bytes",
        LAST_MAX_ALLOCATION.with(Cell::get)
    );
    assert!(LAST_MAX_ALLOCATION.with(Cell::get) < 4 * 1024);

    let mut session = ConversionSession::new(&policy, &limits);
    let tracking = AllocationTracking::start();
    let copied = DataConverter::from(&source)
        .into_target_in::<HashMap<String, String>>(&mut session)
        .expect("borrowed target conversion should copy the populated entry");
    let allocations = tracking.finish();
    assert_eq!(copied, source);
    assert_eq!(allocations, 0, "borrowed target conversion used a large-capacity clone");
    assert!(LAST_MAX_ALLOCATION.with(Cell::get) < 4 * 1024);

    let mut session = ConversionSession::new(&policy, &limits);
    let tracking = AllocationTracking::start();
    let json = DataConverter::from(&source)
        .to_in::<serde_json::Value>(&mut session)
        .expect("a sparse borrowed map should materialize as JSON");
    let allocations = tracking.finish();
    assert_eq!(json["key"], "value");
    assert_eq!(allocations, 0, "StringMap to JSON cloned the full source map");
    assert!(LAST_MAX_ALLOCATION.with(Cell::get) < 4 * 1024);

    let mut session = ConversionSession::new(&policy, &limits);
    let tracking = AllocationTracking::start();
    let json = DataConverter::from(&source)
        .into_target_in::<serde_json::Value>(&mut session)
        .expect("borrowed consumed conversion should materialize as JSON");
    let allocations = tracking.finish();
    assert_eq!(json["key"], "value");
    assert_eq!(allocations, 0, "borrowed consumed conversion cloned the full map");
    assert!(LAST_MAX_ALLOCATION.with(Cell::get) < 4 * 1024);

    let mut session = ConversionSession::new(&policy, &limits);
    let tracking = AllocationTracking::start();
    let reused = DataConverter::from(source)
        .into_target_in::<HashMap<String, String>>(&mut session)
        .expect("owned target conversion should transfer its map");
    let allocations = tracking.finish();
    assert_eq!(reused.len(), 1);
    assert_eq!(allocations, 0, "owned map conversion unexpectedly allocated");
    assert_eq!(LAST_MAX_ALLOCATION.with(Cell::get), 0);
}

#[test]
fn test_borrowed_nested_json_materialization_uses_effective_entries() {
    let mut outer = serde_json::Map::with_capacity(65_536);
    let mut inner = serde_json::Map::with_capacity(65_536);
    inner.insert("number".to_owned(), serde_json::json!(12345678901234567890_u64));
    outer.insert("nested".to_owned(), serde_json::Value::Object(inner));
    let source = serde_json::Value::Object(outer);
    let policy = ConversionPolicy::default();
    let limits = ConversionLimits::default();

    for consume in [false, true] {
        let mut session = ConversionSession::new(&policy, &limits);
        let tracking = AllocationTracking::start();
        let copied = if consume {
            DataConverter::from(&source).into_target_in::<serde_json::Value>(&mut session)
        } else {
            DataConverter::from(&source).to_in::<serde_json::Value>(&mut session)
        }
        .expect("the small nested JSON tree is within default limits");
        let allocations = tracking.finish();
        assert_eq!(copied, source);
        assert_eq!(allocations, 0, "JSON copy allocated using spare object capacity");
        assert!(LAST_MAX_ALLOCATION.with(Cell::get) < 4 * 1024);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn test_deep_json_conversion_and_teardown_on_one_mib_stack_subprocess() {
    const CHILD_MARKER: &str = "RS_DATATYPE_DEEP_JSON_CHILD";
    if std::env::var_os(CHILD_MARKER).is_some() {
        std::thread::Builder::new()
            .name("bounded-json-conversion".to_owned())
            .stack_size(1024 * 1024)
            .spawn(|| {
                use qubit_json::value::SafeJsonValue;

                for object_layer in [false, true] {
                    let mut source = serde_json::Value::Null;
                    for index in 0..3_999 {
                        source = if object_layer {
                            serde_json::Value::Object(serde_json::Map::from_iter([(format!("k{index}"), source)]))
                        } else {
                            serde_json::Value::Array(vec![source])
                        };
                    }
                    let source = SafeJsonValue::new(source);
                    let limits = ConversionLimits::builder()
                        .structured_limits(StructuredConversionLimits::builder().max_depth(4_000).build())
                        .build();
                    let policy = ConversionPolicy::default();
                    let mut session = ConversionSession::new(&policy, &limits);
                    let converted = DataConverter::from(source.as_value())
                        .to_in::<serde_json::Value>(&mut session)
                        .expect("deep borrowed JSON conversion should complete iteratively");
                    let converted = SafeJsonValue::new(converted);
                    assert_eq!(session.structured_nodes_used(), 4_000);
                    drop(converted);
                    drop(source);
                }
            })
            .expect("bounded-stack worker should start")
            .join()
            .expect("deep conversion should not overflow its bounded stack");
        return;
    }

    let status = std::process::Command::new(std::env::current_exe().expect("test executable path"))
        .arg("--exact")
        .arg("test_deep_json_conversion_and_teardown_on_one_mib_stack_subprocess")
        .arg("--nocapture")
        .env(CHILD_MARKER, "1")
        .status()
        .expect("deep conversion subprocess should start");
    assert!(status.success(), "bounded-stack conversion subprocess failed: {status}");
}
