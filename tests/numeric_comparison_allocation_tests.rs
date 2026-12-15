// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================

#![cfg(any(feature = "big-integer", feature = "big-decimal"))]

use std::alloc::GlobalAlloc;
use std::alloc::Layout;
use std::alloc::System;
use std::cell::Cell;
use std::cmp::Ordering;

#[cfg(feature = "big-decimal")]
use bigdecimal::BigDecimal;
use num_bigint::BigInt;
use qubit_datatype::NumberRef;
use qubit_datatype::NumericComparisonPolicy;

struct CountingAllocator;

thread_local! {
    static ALLOCATIONS: Cell<Option<(usize, usize, usize)>> = const { Cell::new(None) };
}

fn record_allocation(size: usize) {
    let _ = ALLOCATIONS.try_with(|allocations| {
        if let Some((count, large_count, total_bytes)) = allocations.get() {
            allocations.set(Some((
                count.saturating_add(1),
                large_count.saturating_add(usize::from(size >= 64 * 1024)),
                total_bytes.saturating_add(size),
            )));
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
        // SAFETY: The caller guarantees that `pointer` was allocated with
        // `layout`.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation(layout.size());
        // SAFETY: The caller guarantees that `layout` is valid.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation(new_size);
        // SAFETY: The caller guarantees the pointer/layout pair is valid.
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
        let _ = ALLOCATIONS.try_with(|allocations| allocations.set(Some((0, 0, 0))));
        Self { armed: true }
    }

    fn finish(mut self) -> (usize, usize, usize) {
        let counts = ALLOCATIONS
            .try_with(|allocations| allocations.replace(None).unwrap_or((0, 0, 0)))
            .unwrap_or((0, 0, 0));
        self.armed = false;
        counts
    }
}

impl Drop for AllocationTracking {
    fn drop(&mut self) {
        if self.armed {
            let _ = ALLOCATIONS.try_with(|allocations| allocations.set(None));
        }
    }
}

fn compare_exact(left: NumberRef<'_>, right: NumberRef<'_>) -> Option<Ordering> {
    left.compare(right, NumericComparisonPolicy::Exact)
}

#[test]
#[cfg(feature = "big-integer")]
fn test_big_integer_float_easy_comparisons_do_not_allocate() {
    let huge_positive = BigInt::from(1_u8) << 4096;
    let huge_negative = -&huge_positive;
    let zero = BigInt::from(0_u8);
    let one = BigInt::from(1_u8);
    let cases = [
        (NumberRef::from(&zero), NumberRef::from(0.0_f64), Ordering::Equal),
        (NumberRef::from(0.0_f64), NumberRef::from(&zero), Ordering::Equal),
        (NumberRef::from(&zero), NumberRef::from(-0.0_f32), Ordering::Equal),
        (NumberRef::from(-0.0_f32), NumberRef::from(&zero), Ordering::Equal),
        (NumberRef::from(&zero), NumberRef::from(-0.0_f64), Ordering::Equal),
        (NumberRef::from(-0.0_f64), NumberRef::from(&zero), Ordering::Equal),
        (NumberRef::from(&zero), NumberRef::from(1.0_f32), Ordering::Less),
        (NumberRef::from(1.0_f32), NumberRef::from(&zero), Ordering::Greater),
        (NumberRef::from(&zero), NumberRef::from(-1.0_f32), Ordering::Greater),
        (NumberRef::from(-1.0_f32), NumberRef::from(&zero), Ordering::Less),
        (NumberRef::from(&zero), NumberRef::from(1.0_f64), Ordering::Less),
        (NumberRef::from(1.0_f64), NumberRef::from(&zero), Ordering::Greater),
        (NumberRef::from(&zero), NumberRef::from(-1.0_f64), Ordering::Greater),
        (NumberRef::from(-1.0_f64), NumberRef::from(&zero), Ordering::Less),
        (
            NumberRef::from(&huge_positive),
            NumberRef::from(-1.0_f64),
            Ordering::Greater,
        ),
        (
            NumberRef::from(-1.0_f64),
            NumberRef::from(&huge_positive),
            Ordering::Less,
        ),
        (
            NumberRef::from(&huge_negative),
            NumberRef::from(1.0_f64),
            Ordering::Less,
        ),
        (
            NumberRef::from(1.0_f64),
            NumberRef::from(&huge_negative),
            Ordering::Greater,
        ),
        (
            NumberRef::from(&huge_positive),
            NumberRef::from(1.0_f64),
            Ordering::Greater,
        ),
        (
            NumberRef::from(1.0_f64),
            NumberRef::from(&huge_positive),
            Ordering::Less,
        ),
        (
            NumberRef::from(&one),
            NumberRef::from(f64::from_bits(1)),
            Ordering::Greater,
        ),
        (
            NumberRef::from(f64::from_bits(1)),
            NumberRef::from(&one),
            Ordering::Less,
        ),
        (
            NumberRef::from(&one),
            NumberRef::from(-f64::from_bits(1)),
            Ordering::Greater,
        ),
        (
            NumberRef::from(-f64::from_bits(1)),
            NumberRef::from(&one),
            Ordering::Less,
        ),
    ];

    for &(left, right, expected) in &cases {
        let (actual, allocations) = count_allocations(|| std::hint::black_box(compare_exact(left, right)));
        assert_eq!(actual, Some(expected));
        assert_eq!(allocations, 0);
    }
}

#[cfg(feature = "big-decimal")]
#[test]
fn test_big_decimal_zero_comparisons_at_scale_boundaries_do_not_allocate() {
    for scale in [0_i64, 4096, -4096, 4097, -4097, i64::MIN, i64::MAX] {
        let coefficient = -(BigInt::from(1_u8) << 1_048_576_usize);
        let decimal = BigDecimal::new(coefficient, scale);
        let decimal_zero = BigDecimal::new(BigInt::from(0_u8), scale);
        for zero in [NumberRef::from(0_i32), NumberRef::from(0.0_f64)] {
            for reverse in [false, true] {
                let (left, right, expected) = if reverse {
                    (zero, NumberRef::from(&decimal), Ordering::Greater)
                } else {
                    (NumberRef::from(&decimal), zero, Ordering::Less)
                };
                let (actual, allocations) = count_allocations(|| {
                    std::hint::black_box(compare_exact(std::hint::black_box(left), std::hint::black_box(right)))
                });
                assert_eq!(actual, Some(expected));
                assert_eq!(allocations, 0, "scale={scale}, reverse={reverse}");
            }
        }
        for (left, right, expected) in [
            (
                NumberRef::from(&decimal_zero),
                NumberRef::from(0.0_f64),
                Ordering::Equal,
            ),
            (
                NumberRef::from(0.0_f64),
                NumberRef::from(&decimal_zero),
                Ordering::Equal,
            ),
            (
                NumberRef::from(&decimal_zero),
                NumberRef::from(-1_i64),
                Ordering::Greater,
            ),
            (
                NumberRef::from(1_i64),
                NumberRef::from(&decimal_zero),
                Ordering::Greater,
            ),
        ] {
            let (actual, allocations) = count_allocations(|| {
                std::hint::black_box(compare_exact(std::hint::black_box(left), std::hint::black_box(right)))
            });
            assert_eq!(actual, Some(expected), "scale={scale}");
            assert_eq!(allocations, 0, "zero coefficient, scale={scale}");
        }
        #[cfg(feature = "big-integer")]
        {
            let positive_integer = BigInt::from(1_u8);
            let negative_integer = BigInt::from(-1_i8);
            let positive_decimal = -&decimal;
            for (left, right, expected) in [
                (
                    NumberRef::from(&positive_decimal),
                    NumberRef::from(&negative_integer),
                    Ordering::Greater,
                ),
                (
                    NumberRef::from(&negative_integer),
                    NumberRef::from(&positive_decimal),
                    Ordering::Less,
                ),
                (
                    NumberRef::from(&decimal),
                    NumberRef::from(&positive_integer),
                    Ordering::Less,
                ),
                (
                    NumberRef::from(&positive_integer),
                    NumberRef::from(&decimal),
                    Ordering::Greater,
                ),
            ] {
                let (actual, allocations) = count_allocations(|| {
                    std::hint::black_box(compare_exact(std::hint::black_box(left), std::hint::black_box(right)))
                });
                assert_eq!(actual, Some(expected), "scale={scale}");
                assert_eq!(allocations, 0, "BigInt mixed comparison, scale={scale}");
            }
        }
    }
}

#[cfg(feature = "big-decimal")]
#[test]
fn test_big_decimal_zero_and_opposite_sign_comparisons_do_not_allocate() {
    for scale in [4096_i64, 4097, i64::MIN, i64::MAX] {
        let positive = BigDecimal::new(BigInt::from(1_u8) << 4096_usize, scale);
        let negative = -&positive;
        for (left, right, expected) in [
            (NumberRef::from(&positive), NumberRef::from(0_i32), Ordering::Greater),
            (NumberRef::from(0_i32), NumberRef::from(&positive), Ordering::Less),
            (NumberRef::from(&negative), NumberRef::from(0.0_f64), Ordering::Less),
            (NumberRef::from(0.0_f64), NumberRef::from(&negative), Ordering::Greater),
            (NumberRef::from(&positive), NumberRef::from(-1.0_f64), Ordering::Greater),
            (NumberRef::from(-1.0_f64), NumberRef::from(&positive), Ordering::Less),
            (NumberRef::from(&negative), NumberRef::from(1_i64), Ordering::Less),
            (NumberRef::from(1_i64), NumberRef::from(&negative), Ordering::Greater),
        ] {
            let (actual, allocations) = count_allocations(|| {
                std::hint::black_box(left).compare(std::hint::black_box(right), NumericComparisonPolicy::Exact)
            });
            assert_eq!(actual, Some(expected), "scale={scale}");
            assert_eq!(allocations, 0, "scale={scale}, expected={expected:?}");
        }
    }
}

#[cfg(all(feature = "big-decimal", feature = "big-integer"))]
#[test]
fn test_big_decimal_mixed_same_sign_comparisons_avoid_large_coefficient_copies() {
    let coefficient = BigInt::from(1_u8) << 1_048_576_usize;
    let positive_decimal = BigDecimal::new(coefficient.clone(), 0);
    let negative_decimal = BigDecimal::new(-&coefficient, 0);
    let positive_big_integer = coefficient.clone();
    let negative_big_integer = -&coefficient;

    for (case_index, (decimal, other, expected)) in [
        (
            NumberRef::from(&positive_decimal),
            NumberRef::from(&positive_big_integer),
            Ordering::Equal,
        ),
        (
            NumberRef::from(&positive_big_integer),
            NumberRef::from(&positive_decimal),
            Ordering::Equal,
        ),
        (
            NumberRef::from(&negative_decimal),
            NumberRef::from(&negative_big_integer),
            Ordering::Equal,
        ),
        (
            NumberRef::from(&negative_big_integer),
            NumberRef::from(&negative_decimal),
            Ordering::Equal,
        ),
        (
            NumberRef::from(&positive_decimal),
            NumberRef::from(i128::MAX),
            Ordering::Greater,
        ),
        (
            NumberRef::from(i128::MAX),
            NumberRef::from(&positive_decimal),
            Ordering::Less,
        ),
        (
            NumberRef::from(&negative_decimal),
            NumberRef::from(i128::MIN),
            Ordering::Less,
        ),
        (
            NumberRef::from(i128::MIN),
            NumberRef::from(&negative_decimal),
            Ordering::Greater,
        ),
        (
            NumberRef::from(&positive_decimal),
            NumberRef::from(u128::MAX),
            Ordering::Greater,
        ),
        (
            NumberRef::from(u128::MAX),
            NumberRef::from(&positive_decimal),
            Ordering::Less,
        ),
        (
            NumberRef::from(&positive_decimal),
            NumberRef::from(f64::MAX),
            Ordering::Greater,
        ),
        (
            NumberRef::from(f64::MAX),
            NumberRef::from(&positive_decimal),
            Ordering::Less,
        ),
        (
            NumberRef::from(&positive_decimal),
            NumberRef::from(f32::MAX),
            Ordering::Greater,
        ),
        (
            NumberRef::from(f32::MAX),
            NumberRef::from(&positive_decimal),
            Ordering::Less,
        ),
        (
            NumberRef::from(&negative_decimal),
            NumberRef::from(f32::MIN),
            Ordering::Less,
        ),
        (
            NumberRef::from(f32::MIN),
            NumberRef::from(&negative_decimal),
            Ordering::Greater,
        ),
        (
            NumberRef::from(&negative_decimal),
            NumberRef::from(f64::MIN),
            Ordering::Less,
        ),
        (
            NumberRef::from(f64::MIN),
            NumberRef::from(&negative_decimal),
            Ordering::Greater,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        for policy in [NumericComparisonPolicy::Exact, NumericComparisonPolicy::Approximate] {
            let (actual, allocations, large_allocations, _) =
                count_allocation_details(|| std::hint::black_box(decimal).compare(std::hint::black_box(other), policy));
            eprintln!(
                "case {case_index}, {policy:?}: {allocations} allocation(s), {large_allocations} large allocation(s)"
            );
            assert_eq!(actual, Some(expected), "case {case_index}, {policy:?}");
            assert_eq!(
                large_allocations, 0,
                "case {case_index}, {policy:?} allocated large buffers"
            );
        }
    }
}

#[cfg(all(feature = "big-decimal", feature = "big-integer"))]
#[test]
fn test_big_decimal_approximate_overflow_projection_avoids_large_coefficient_copy() {
    let coefficient = BigInt::from(1_u8) << 8_192_usize;
    for scale in [1_000_i64, -1_000, 0] {
        let decimal = BigDecimal::new(coefficient.clone(), scale);
        let decimal_ref = NumberRef::from(&decimal);
        let float_ref = NumberRef::from(0.0_f64);
        for (left, right, ordering) in [
            (decimal_ref, float_ref, Ordering::Greater),
            (float_ref, decimal_ref, Ordering::Less),
        ] {
            let (approximate, approximate_allocations, approximate_large_allocations, _) =
                count_allocation_details(|| {
                    std::hint::black_box(left)
                        .compare(std::hint::black_box(right), NumericComparisonPolicy::Approximate)
                });
            let (exact, exact_allocations, exact_large_allocations, _) = count_allocation_details(|| {
                std::hint::black_box(left).compare(std::hint::black_box(right), NumericComparisonPolicy::Exact)
            });
            assert_eq!(approximate, Some(ordering), "scale={scale}");
            assert_eq!(exact, Some(ordering), "scale={scale}");
            assert_eq!(approximate_allocations, exact_allocations, "scale={scale}");
            assert_eq!(approximate_large_allocations, 0, "scale={scale}");
            assert_eq!(exact_large_allocations, 0, "scale={scale}");
            if scale == 0 {
                assert_eq!(approximate_allocations, 0);
            }
        }
    }
}

#[cfg(all(feature = "big-decimal", feature = "big-integer"))]
#[test]
fn test_big_decimal_approximate_large_positive_scale_overflow_avoids_projection_allocation() {
    for (bits, scale) in [(13_000_usize, 3_100_i64), (50_000, 13_000)] {
        let coefficient = BigInt::from(1_u8) << bits;
        let decimal = BigDecimal::new(coefficient, scale);
        let decimal_ref = NumberRef::from(&decimal);
        let zero = NumberRef::from(0.0_f64);
        for (left, right, expected) in [
            (decimal_ref, zero, Ordering::Greater),
            (zero, decimal_ref, Ordering::Less),
        ] {
            let (actual, allocations, large_allocations, total_bytes) = count_allocation_details(|| {
                std::hint::black_box(left).compare(std::hint::black_box(right), NumericComparisonPolicy::Approximate)
            });
            let (exact, exact_allocations, exact_large_allocations, exact_total_bytes) =
                count_allocation_details(|| {
                    std::hint::black_box(left).compare(std::hint::black_box(right), NumericComparisonPolicy::Exact)
                });
            eprintln!(
                "bits={bits}, scale={scale}: approximate {allocations} allocation(s)/{total_bytes} byte(s); exact {exact_allocations} allocation(s)/{exact_total_bytes} byte(s); {actual:?}"
            );
            assert_eq!(actual, Some(expected), "bits={bits}, scale={scale}");
            assert_eq!(actual, exact, "bits={bits}, scale={scale}");
            assert_eq!(allocations, exact_allocations, "bits={bits}, scale={scale}");
            assert_eq!(total_bytes, exact_total_bytes, "bits={bits}, scale={scale}");
            assert_eq!(large_allocations, 0, "bits={bits}, scale={scale}");
            assert_eq!(exact_large_allocations, 0, "bits={bits}, scale={scale}");
        }
    }
}

#[cfg(any(feature = "big-integer", feature = "big-decimal"))]
fn count_allocations<T>(operation: impl FnOnce() -> T) -> (T, usize) {
    let tracking = AllocationTracking::start();
    let result = operation();
    let (allocations, _, _) = tracking.finish();
    (result, allocations)
}

#[cfg(all(feature = "big-decimal", feature = "big-integer"))]
fn count_allocation_details<T>(operation: impl FnOnce() -> T) -> (T, usize, usize, usize) {
    let tracking = AllocationTracking::start();
    let result = operation();
    let (allocations, large_allocations, total_bytes) = tracking.finish();
    (result, allocations, large_allocations, total_bytes)
}
