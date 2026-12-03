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
}

fn record_allocation(size: usize) {
    let _ = LARGE_ALLOCATIONS.try_with(|count| {
        if let Some(current) = count.get() {
            count.set(Some(current.saturating_add(usize::from(size >= 4 * 1024))));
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
        Self { armed: true }
    }

    fn finish(mut self) -> usize {
        let count = LARGE_ALLOCATIONS
            .try_with(|count| count.replace(None).unwrap_or(0))
            .unwrap_or(0);
        self.armed = false;
        count
    }
}

impl Drop for AllocationTracking {
    fn drop(&mut self) {
        if self.armed {
            let _ = LARGE_ALLOCATIONS.try_with(|count| count.set(None));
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
