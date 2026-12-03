// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Canonical serialization support for string maps.

#[cfg(feature = "json")]
use std::collections::HashMap;

#[cfg(feature = "json")]
use serde::Serialize;
#[cfg(feature = "json")]
use serde::Serializer;
#[cfg(feature = "json")]
use serde::ser::SerializeMap;

const CANONICAL_PREFIX_CAPACITY: usize = 8;

/// A fixed-capacity lexicographic prefix of borrowed string-map entries.
pub(in crate::converter::data_converter) struct CanonicalStringMapPrefix<'a> {
    /// Borrowed entries retained in ascending key order.
    entries: [Option<(&'a String, &'a String)>; CANONICAL_PREFIX_CAPACITY],
    /// Number of initialized entries in the prefix.
    len: usize,
}

impl<'a> CanonicalStringMapPrefix<'a> {
    /// Returns the ordered prefix entries.
    pub(in crate::converter::data_converter) fn iter(&self) -> impl Iterator<Item = (&'a String, &'a String)> + '_ {
        self.entries[..self.len].iter().flatten().copied()
    }

    /// Returns the number of entries in the prefix.
    pub(in crate::converter::data_converter) const fn len(&self) -> usize {
        self.len
    }

    /// Returns whether the prefix reached its fixed capacity.
    pub(in crate::converter::data_converter) const fn is_full(&self) -> bool {
        self.len == CANONICAL_PREFIX_CAPACITY
    }

    /// Returns the greatest key in this non-empty prefix.
    pub(in crate::converter::data_converter) fn last_key(&self) -> Option<&'a String> {
        self.entries
            .get(self.len.checked_sub(1)?)
            .copied()
            .flatten()
            .map(|(key, _)| key)
    }
}

/// Builds the smallest fixed-capacity entries in lexicographic key order.
///
/// This uses only stack storage regardless of input size.
///
/// # Parameters
///
/// * `entries` - Borrowed map entries to consider for the smallest prefix.
///
/// # Returns
///
/// The smallest entries in ascending key order, capped at the fixed capacity.
#[must_use]
pub(in crate::converter::data_converter) fn canonical_string_map_prefix<'a>(
    entries: impl IntoIterator<Item = (&'a String, &'a String)>,
) -> CanonicalStringMapPrefix<'a> {
    let mut prefix = CanonicalStringMapPrefix {
        entries: [None; CANONICAL_PREFIX_CAPACITY],
        len: 0,
    };
    for (key, value) in entries {
        let insertion =
            prefix.entries[..prefix.len].partition_point(|entry| entry.is_some_and(|(existing, _)| existing < key));
        if prefix.is_full() && insertion == prefix.len {
            continue;
        }
        let new_len = prefix.len.min(CANONICAL_PREFIX_CAPACITY - 1) + 1;
        for index in (insertion + 1..new_len).rev() {
            prefix.entries[index] = prefix.entries[index - 1];
        }
        prefix.entries[insertion] = Some((key, value));
        prefix.len = new_len;
    }
    prefix
}

/// Sorts entries whose keys follow an already-processed canonical key.
///
/// # Parameters
///
/// * `entries` - Borrowed map entries to filter and sort.
/// * `last_key` - Exclusive lower key bound already processed.
///
/// # Returns
///
/// Borrowed entries with keys greater than `last_key`, sorted ascending.
#[must_use]
pub(in crate::converter::data_converter) fn sorted_string_map_entries_after<'a>(
    entries: impl IntoIterator<Item = (&'a String, &'a String)>,
    last_key: &str,
) -> Vec<(&'a String, &'a String)> {
    let mut entries = entries
        .into_iter()
        .filter(|(key, _)| key.as_str() > last_key)
        .collect::<Vec<_>>();
    entries.sort_unstable_by_key(|(key, _)| *key);
    entries
}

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
#[cfg(feature = "json")]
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
        let prefix = canonical_string_map_prefix(self.value.iter());
        let mut map = serializer.serialize_map(Some(self.value.len()))?;
        for (key, value) in prefix.iter() {
            map.serialize_entry(key, value)?;
        }
        if prefix.is_full() && self.value.len() > prefix.len() {
            let last_prefix_key = prefix.last_key().expect("a full prefix contains an entry");
            let suffix = sorted_string_map_entries_after(self.value.iter(), last_prefix_key);
            for (key, value) in suffix {
                map.serialize_entry(key, value)?;
            }
        }
        map.end()
    }
}
