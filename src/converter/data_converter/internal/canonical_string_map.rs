// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Canonical serialization support for string maps.

use std::collections::HashMap;

#[cfg(feature = "json")]
use serde::Serialize;
#[cfg(feature = "json")]
use serde::Serializer;
#[cfg(feature = "json")]
use serde::ser::SerializeMap;

const CANONICAL_PREFIX_CAPACITY: usize = 8;

/// Borrows a string map and serializes its entries in lexicographic key order.
#[cfg(feature = "json")]
pub(in crate::converter::data_converter) struct CanonicalStringMap<'a> {
    /// String map whose entries are serialized in canonical order.
    pub(in crate::converter::data_converter) value: &'a HashMap<String, String>,
}

/// Collects borrowed map entries in lexicographic key order.
///
/// # Parameters
///
/// * `value` - String map whose entries need canonical ordering.
///
/// # Returns
///
/// Borrowed entries sorted by ascending key.
#[must_use]
pub(in crate::converter::data_converter) fn sorted_string_map_entries(
    value: &HashMap<String, String>,
) -> Vec<(&String, &String)> {
    let mut entries = value.iter().collect::<Vec<_>>();
    entries.sort_unstable_by_key(|(key, _)| *key);
    entries
}

#[cfg(feature = "json")]
impl Serialize for CanonicalStringMap<'_> {
    /// Serializes map entries in lexicographic key order.
    ///
    /// # Type Parameters
    ///
    /// * `S` - Serializer receiving the map entries.
    ///
    /// # Parameters
    ///
    /// * `serializer` - Serializer receiving the ordered string map.
    ///
    /// # Returns
    ///
    /// The serializer result after emitting every map entry.
    ///
    /// # Errors
    ///
    /// Returns the serializer error when initializing the map, writing an
    /// entry, or ending the map fails.
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut prefix = [None; CANONICAL_PREFIX_CAPACITY];
        let mut prefix_len = 0;
        for (key, value) in self.value {
            let insertion = prefix[..prefix_len]
                .partition_point(|entry| entry.is_some_and(|(existing, _)| existing < key));
            if prefix_len == CANONICAL_PREFIX_CAPACITY && insertion == prefix_len {
                continue;
            }
            let new_len = prefix_len.min(CANONICAL_PREFIX_CAPACITY - 1) + 1;
            for index in (insertion + 1..new_len).rev() {
                prefix[index] = prefix[index - 1];
            }
            prefix[insertion] = Some((key, value));
            prefix_len = new_len;
        }

        let mut map = serializer.serialize_map(Some(self.value.len()))?;
        for (key, value) in prefix[..prefix_len].iter().flatten().copied() {
            map.serialize_entry(key, value)?;
        }
        if prefix_len == CANONICAL_PREFIX_CAPACITY && self.value.len() > prefix_len {
            let last_prefix_key = prefix[prefix_len - 1]
                .expect("a full canonical prefix contains a final entry")
                .0;
            let mut suffix = self
                .value
                .iter()
                .filter(|(key, _)| *key > last_prefix_key)
                .collect::<Vec<_>>();
            suffix.sort_unstable_by_key(|(key, _)| *key);
            for (key, value) in suffix {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}
