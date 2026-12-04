// =============================================================================
//    Copyright (c) 2025 - 2026 Haixing Hu.
//
//    SPDX-License-Identifier: Apache-2.0
//
//    Licensed under the Apache License, Version 2.0.
// =============================================================================
//! Runtime data type descriptors and policy-driven conversion utilities.
//!
//! The default feature set is empty and exposes the lightweight [`DataType`]
//! vocabulary plus [`DataTypeOf`]. The lightweight `duration` feature adds
//! Duration units, text codecs, and Serde field adapters. Optional `time`,
//! `big-integer`, `big-decimal`, `url`, and `json` features add mappings for
//! external types; `big-number` enables both big-number families. The
//! `converter` feature includes `duration` and enables core scalar, string, and
//! Duration conversions. Combine it with a rich-type feature to enable
//! conversions for that family, or use `all`.
//!
//! # Conversion contract
//!
//! With `converter`, representative paths include strings to numeric,
//! boolean, character, and Duration values; core scalars to String; integers
//! to numeric, boolean, and Duration values; and Duration to integers and
//! String. Boolean and character sources also have numeric paths. A path's
//! implementation does not guarantee that every value is accepted: the
//! selected policy and target range still apply. `time`, `big-integer`,
//! `big-decimal`, `url`, and `json` add their documented paths when combined
//! with `converter`; JSON also enables StringMap parsing and formatting.
//! `HashMap<String, String>` always has the `StringMap` descriptor through
//! [`DataTypeOf`], including in the default feature set; conversion requires
//! `converter` and the relevant paths are feature-gated.
//! Built-in JSON text to `serde_json::Value` uses a dedicated last-wins
//! materializer: it preserves literal keys and keeps the final value for
//! duplicate object keys. Generic `AdmittedConversion::decode_json::<T>`
//! remains typed Serde deserialization using `T`'s implementation. JSON text
//! to `StringMap` uses a separate duplicate-aware visitor and accepts only
//! objects with unique keys and string values; it rejects duplicates before
//! materialization discards their repeated occurrence. Arrays and objects with
//! non-string values are valid `Value` targets but invalid `StringMap` targets,
//! reported as `InvalidValue` with a `Deserialize` JSON diagnostic. Discover
//! paths compiled into the current build with
//! [`ConversionCapabilities::supports`](https://docs.rs/qubit-datatype/latest/qubit_datatype/struct.ConversionCapabilities.html#method.supports)
//! and
//! [`ConversionCapabilities::supported_targets`](https://docs.rs/qubit-datatype/latest/qubit_datatype/struct.ConversionCapabilities.html#method.supported_targets).
//! These APIs are available with `converter`.
//! This capability matrix describes built-in targets only. Each conversion
//! session admits the source before dispatch. Built-in adapters skip the
//! matrix check for an `Unset` source and return `Missing`; other unsupported
//! built-in pairs return `DataConversionErrorKind::Unsupported`. Custom
//! targets implement `DataConversionTarget` and may accept pairs absent from
//! the built-in matrix. Conversions are not chained
//! implicitly.
//!
//! The built-in String-to-`serde_json::Value` path preserves object keys as
//! written and keeps the last value for duplicate keys, including protocol
//! names such as `$serde_json::private::Number`. This behavior is limited to
//! that built-in materialization path. Generic
//! `AdmittedConversion::decode_json` uses the requested type's Serde
//! implementation; `StringMap` uses its duplicate-rejecting visitor. The
//! strict JSON number grammar accepts negative integer tokens in the `i64`
//! range, nonnegative integer tokens in the `u64` range, and fractional or
//! exponent tokens only when they parse as finite `f64` values. An
//! out-of-range token receives the value-free `NumberOutOfRange` diagnostic;
//! JSON encoding applies the same domain. With
//! `serde_json/arbitrary_precision`, an already materialized `Value` such as
//! `1e400` can retain identity, but text decoding still applies this strict
//! domain and encoding rejects it. Once a `Value` is returned, later recursive
//! operations such as caller-side cloning and dropping follow
//! `serde_json::Value`'s own behavior and are outside conversion-session
//! accounting.
//! JSON decode diagnostics report character columns for `InvalidJson` and
//! `NumberOutOfRange`, and byte columns for `Deserialize`. JSON serialization
//! failures and budget errors have no decode diagnostic.
//!
//! Built-in String-to-`Value` conversion checks normalized text size, admits
//! the value against the root-counted structural budget, then materializes
//! last-wins JSON with a 127-open-container limit. Structural depth counts the
//! root scalar or container as depth one. Therefore 127 nested containers
//! followed by a scalar succeed at depth 128; an empty terminal container at
//! that same structural depth reaches the text decoder's `Deserialize`
//! boundary. Depth 129 is rejected first as `StructuredDepth` under the
//! default depth 128; raising that budget reveals the text boundary for a
//! terminal scalar as well. Generic typed decoding and already materialized
//! `Value` conversion do not use this built-in text container limit.
//!
//! `NumericConversionPolicy` configures fractional-to-integer conversion,
//! numeric-to-float rounding, and text-to-float rounding independently.
//! For approximate comparison, positive-scale `BigDecimal` projection uses
//! correctly rounded decimal parsing after conservative overflow and tiny
//! value checks; negative-scale projection retains its bounded integer path.
//! This only affects approximate comparison and does not relax strict numeric
//! conversion.
//! `NumericConversionLimits` and `ConversionLimits` bound resource usage
//! separately. The strict/default profile rejects truncation and
//! precision loss. `ConversionPolicy::lossy` permits finite
//! decimal/float truncation toward zero, IEEE nearest-even float rounding, and
//! Duration half-up rounding. Duration-to-integer and Duration-to-String
//! require exact divisibility unless `DurationRoundingPolicy::HalfUp` is
//! selected explicitly. Duration-to-String rounds in its selected output
//! unit; if the rounded count would represent a value greater than
//! `Duration::MAX`, it returns `OutOfRange`. Duration-to-integer conversion
//! separately checks the requested integer type's representable range. This
//! differs from the Serde `duration_millis_with_unit` adapter, which saturates
//! its serialized millisecond count.
//!
//! A reusable conversion session reports stable resource facts through
//! `DataConversionError` accessors without exposing its accounting backend.
//! The session's output-byte budget is shared by built-in `String`
//! conversions, custom targets using `AdmittedConversion::write_string`, and
//! JSON encoding through `AdmittedConversion::encode_json` when the `json`
//! feature is enabled. It counts UTF-8 `String` bytes and encoded JSON bytes.
//! Each output operation commits its bytes on success. Custom targets'
//! independently produced output is not automatically accounted for.
//! Built-in `String` conversions retain the same accounting for borrowed and
//! owned sources; each `String` source is normalized exactly once.
//!
//! Strings are not trimmed by default and are normalized exactly once.
//! Boolean text defaults to `true` and `false`, matched with ASCII
//! case-insensitive comparison; literal case sensitivity is configurable
//! independently. Literal matches take precedence over length checks. An
//! unmatched value is then checked against the text length limit, integer
//! lexical syntax, and `BooleanNumericPolicy` (which defaults to
//! `ZeroOrOne`). Set it to `Reject` to accept literals only. By default,
//! Duration text rejects omitted suffixes and accepts
//! `[0-9]+(ns|us|µs|μs|ms|s|min|h|d)`. Strict mode accepts all three
//! microsecond spellings; lenient mode additionally accepts `m` for minutes.
//!
//! A capability query covers built-in targets. Session admission happens
//! before target dispatch; a built-in adapter skips its matrix check for
//! `Unset` and returns `Missing`. Custom targets can add pairs beyond that
//! matrix. This example demonstrates the distinction and admission order
//! (with `converter`).
//!
//! ```
//! # #[cfg(feature = "converter")]
//! # {
//! use qubit_datatype::ConversionLimits;
//! use qubit_datatype::ConversionOperationLimits;
//! use qubit_datatype::ConversionPolicy;
//! use qubit_datatype::ConversionSession;
//! use qubit_datatype::DataConversionErrorKind;
//! use qubit_datatype::DataConversionTarget;
//! use qubit_datatype::DataConverter;
//! use qubit_datatype::DataType;
//! use qubit_datatype::DataTypeOf;
//!
//! struct CustomBool;
//! impl DataTypeOf for CustomBool {
//!     const DATA_TYPE: DataType = DataType::Bool;
//! }
//! impl DataConversionTarget for CustomBool {
//!     fn convert(input: qubit_datatype::AdmittedConversion<'_, '_, '_>)
//!         -> Result<Self, qubit_datatype::DataConversionError> {
//!         assert_eq!(input.source().data_type(), DataType::Char);
//!         Ok(Self)
//!     }
//! }
//!
//! assert_eq!(
//!     DataConverter::from('x').to::<bool>().unwrap_err().kind(),
//!     DataConversionErrorKind::Unsupported,
//! );
//! assert!(DataConverter::from('x').to::<CustomBool>().is_ok());
//! let target = DataConverter::from('x');
//! assert_eq!(
//!     target.to::<bool>().unwrap_err().kind(),
//!     DataConversionErrorKind::Unsupported,
//! );
//! assert_eq!(
//!     DataConverter::Unset(DataType::Char).to::<bool>().unwrap_err().kind(),
//!     DataConversionErrorKind::Missing,
//! );
//! let zero_items = ConversionLimits::builder()
//!     .operation_limits(ConversionOperationLimits::builder().max_items(0).build())
//!     .build();
//! let policy = ConversionPolicy::default();
//! let mut borrowed_session = ConversionSession::new(&policy, &zero_items);
//! let borrowed_unset = DataConverter::Unset(DataType::Bool);
//! assert_eq!(
//!     borrowed_unset.to_in::<bool>(&mut borrowed_session).unwrap_err().kind(),
//!     DataConversionErrorKind::LimitExceeded,
//! );
//! assert_eq!(borrowed_session.items_used(), 0);
//! let mut consumed_session = ConversionSession::new(&policy, &zero_items);
//! assert_eq!(
//!     DataConverter::Unset(DataType::Bool)
//!         .into_target_in::<bool>(&mut consumed_session)
//!         .unwrap_err()
//!         .kind(),
//!     DataConversionErrorKind::LimitExceeded,
//! );
//! assert_eq!(consumed_session.items_used(), 0);
//! let one_item = ConversionLimits::builder()
//!     .operation_limits(ConversionOperationLimits::builder().max_items(1).build())
//!     .build();
//! let mut borrowed_session = ConversionSession::new(&policy, &one_item);
//! assert_eq!(
//!     borrowed_unset.to_in::<bool>(&mut borrowed_session).unwrap_err().kind(),
//!     DataConversionErrorKind::Missing,
//! );
//! assert_eq!(borrowed_session.items_used(), 1);
//! let mut consumed_session = ConversionSession::new(&policy, &one_item);
//! assert_eq!(
//!     DataConverter::Unset(DataType::Bool)
//!         .into_target_in::<bool>(&mut consumed_session)
//!         .unwrap_err()
//!         .kind(),
//!     DataConversionErrorKind::Missing,
//! );
//! assert_eq!(consumed_session.items_used(), 1);
//! let limits = ConversionLimits::builder()
//!     .operation_limits(ConversionOperationLimits::builder().max_items(0).build())
//!     .build();
//! assert_eq!(
//!     target.to_with::<bool>(&Default::default(), &limits).unwrap_err().kind(),
//!     DataConversionErrorKind::LimitExceeded,
//! );
//! # }
//! ```

//! With `converter`, Boolean literals are matched before integer fallback.
//!
//! ```
//! # #[cfg(feature = "converter")]
//! # {
//! use qubit_datatype::{BooleanConversionPolicy, BooleanNumericPolicy, ConversionPolicy, DataConversionErrorKind, DataConverter, InvalidValueReason};
//!
//! assert!(DataConverter::from("+01").to::<bool>().unwrap());
//! assert!(!DataConverter::from("-0").to::<bool>().unwrap());
//! assert_eq!(
//!     DataConverter::from("2").to::<bool>().unwrap_err().kind(),
//!     DataConversionErrorKind::InvalidValue,
//! );
//! assert_eq!(
//!     DataConverter::from("2").to::<bool>().unwrap_err().reason(),
//!     Some(&InvalidValueReason::InvalidBoolean),
//! );
//! let policy = ConversionPolicy::builder()
//!     .boolean_policy(
//!         BooleanConversionPolicy::builder()
//!             .numeric_policy(BooleanNumericPolicy::Reject)
//!             .build()
//!             .unwrap(),
//!     )
//!     .build();
//! assert_eq!(
//!     DataConverter::from("1").to_with::<bool>(&policy, &Default::default())
//!         .unwrap_err().kind(),
//!     DataConversionErrorKind::InvalidValue,
//! );
//! # }
//! ```
//!
//! # Example
//!
//! ```
//! # #[cfg(feature = "converter")]
//! # {
//! use qubit_datatype::{
//!     ConversionLimits, ConversionPolicy, DataConversionErrorKind,
//!     DataConverter, InvalidValueReason,
//! };
//!
//! let error = DataConverter::from("3.9").to::<i32>().unwrap_err();
//! assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
//! assert_eq!(error.reason(), Some(&InvalidValueReason::PrecisionLoss));
//!
//! let lossy = ConversionPolicy::lossy();
//! let limits = ConversionLimits::default();
//! assert_eq!(
//!     DataConverter::from(" 3.9 ").to_with::<i32>(&lossy, &limits),
//!     Ok(3),
//! );
//! # }
//! ```
//!
//! The example below checks both the compiled capability and the result of a
//! conversion. It is available when the `converter` feature is enabled.
//!
//! ```
//! # #[cfg(feature = "converter")]
//! # fn example() -> Result<(), qubit_datatype::DataConversionError> {
//! use qubit_datatype::ConversionCapabilities;
//! use qubit_datatype::DataConverter;
//! use qubit_datatype::DataType;
//!
//! let capabilities = ConversionCapabilities::current();
//! assert!(capabilities.supports(DataType::Int32, DataType::String));
//! assert_eq!(DataConverter::from(42_i32).to::<String>()?, "42");
//! # Ok(())
//! # }
//! # #[cfg(feature = "converter")]
//! # example().unwrap();
//! ```

#![deny(missing_docs)]

/// Data type descriptors and compile-time type mappings.
pub mod datatype;

/// Policy-driven numeric comparison primitives.
pub mod numeric;

/// Lightweight Duration units and text codecs.
#[cfg(feature = "duration")]
pub mod duration;

#[cfg(feature = "duration")]
#[path = "serde/mod.rs"]
mod serde_impl;

/// Serde adapters for Duration interchange formats.
///
/// Use these modules with `#[serde(with = "...")]` when a field requires a
/// stable numeric or unit-suffixed Duration representation.
#[cfg(feature = "duration")]
pub mod serde {
    pub use super::serde_impl::duration_millis;
    pub use super::serde_impl::duration_millis_with_unit;
    pub use super::serde_impl::duration_millis_with_unit_exact;
    pub use super::serde_impl::duration_with_unit;
}

/// Runtime value conversion utilities.
#[cfg(feature = "converter")]
pub mod converter;

#[cfg(feature = "converter")]
pub use converter::AdmittedConversion;
#[cfg(feature = "converter")]
pub use converter::AdmittedScalarItem;
#[cfg(feature = "converter")]
pub use converter::AdmittedScalarSource;
#[cfg(feature = "converter")]
pub use converter::BlankStringPolicy;
#[cfg(feature = "converter")]
pub use converter::BooleanConversionPolicy;
#[cfg(feature = "converter")]
pub use converter::BooleanConversionPolicyBuilder;
#[cfg(feature = "converter")]
pub use converter::BooleanLiteralConflictError;
#[cfg(feature = "converter")]
pub use converter::BooleanNumericPolicy;
#[cfg(feature = "converter")]
pub use converter::CollectionConversionLimits;
#[cfg(feature = "converter")]
pub use converter::CollectionConversionLimitsBuilder;
#[cfg(feature = "converter")]
pub use converter::CollectionConversionPolicy;
#[cfg(feature = "converter")]
pub use converter::CollectionConversionPolicyBuilder;
#[cfg(feature = "converter")]
pub use converter::ConversionCapabilities;
#[cfg(feature = "converter")]
pub use converter::ConversionLimits;
#[cfg(feature = "converter")]
pub use converter::ConversionLimitsBuilder;
#[cfg(feature = "converter")]
pub use converter::ConversionOperationLimits;
#[cfg(feature = "converter")]
pub use converter::ConversionOperationLimitsBuilder;
#[cfg(feature = "converter")]
pub use converter::ConversionPolicy;
#[cfg(feature = "converter")]
pub use converter::ConversionPolicyBuilder;
#[cfg(feature = "converter")]
pub use converter::ConversionResource;
#[cfg(feature = "converter")]
pub use converter::ConversionSession;
#[cfg(feature = "converter")]
pub use converter::ConversionStringWriter;
#[cfg(feature = "converter")]
pub use converter::DataConversionError;
#[cfg(feature = "converter")]
pub use converter::DataConversionErrorKind;
#[cfg(feature = "converter")]
pub use converter::DataConversionTarget;
#[cfg(feature = "converter")]
pub use converter::DataConverter;
#[cfg(feature = "converter")]
pub use converter::DataConverters;
#[cfg(feature = "converter")]
pub use converter::DataFormat;
#[cfg(feature = "converter")]
pub use converter::DataListConversionError;
#[cfg(feature = "converter")]
pub use converter::DurationConversionLimits;
#[cfg(feature = "converter")]
pub use converter::DurationConversionLimitsBuilder;
#[cfg(feature = "converter")]
pub use converter::DurationConversionPolicy;
#[cfg(feature = "converter")]
pub use converter::DurationConversionPolicyBuilder;
#[cfg(feature = "converter")]
pub use converter::DurationRoundingPolicy;
#[cfg(feature = "converter")]
pub use converter::EmptyItemPolicy;
#[cfg(feature = "converter")]
pub use converter::FloatRoundingPolicy;
#[cfg(feature = "converter")]
pub use converter::FractionalToIntegerPolicy;
#[cfg(feature = "converter")]
pub use converter::InvalidValueReason;
#[cfg(feature = "converter")]
pub use converter::JsonConversionDiagnostic;
#[cfg(feature = "converter")]
pub use converter::JsonConversionErrorCategory;
#[cfg(feature = "converter")]
pub use converter::NumericConversionLimits;
#[cfg(feature = "converter")]
pub use converter::NumericConversionLimitsBuilder;
#[cfg(feature = "converter")]
pub use converter::NumericConversionPolicy;
#[cfg(feature = "converter")]
pub use converter::NumericConversionPolicyBuilder;
#[cfg(feature = "converter")]
pub use converter::ScalarItem;
#[cfg(feature = "converter")]
pub use converter::ScalarItemError;
#[cfg(feature = "converter")]
pub use converter::ScalarItems;
#[cfg(feature = "converter")]
pub use converter::ScalarStringDataConverters;
#[cfg(feature = "converter")]
pub use converter::StringConversionPolicy;
#[cfg(feature = "converter")]
pub use converter::StringConversionPolicyBuilder;
#[cfg(feature = "converter")]
pub use converter::StringNormalizationError;
#[cfg(feature = "converter")]
pub use converter::StructuredConversionLimits;
#[cfg(feature = "converter")]
pub use converter::StructuredConversionLimitsBuilder;
pub use datatype::DataType;
pub use datatype::DataTypeCategory;
pub use datatype::DataTypeOf;
pub use datatype::DataTypeParseError;
#[cfg(feature = "duration")]
pub use duration::DurationOverflowError;
#[cfg(feature = "duration")]
pub use duration::DurationParseError;
#[cfg(feature = "duration")]
pub use duration::DurationPrecisionLossError;
#[cfg(feature = "duration")]
pub use duration::DurationTextOptions;
#[cfg(feature = "duration")]
pub use duration::DurationTextOptionsBuilder;
#[cfg(feature = "duration")]
pub use duration::DurationUnit;
#[cfg(feature = "duration")]
pub use duration::DurationUnitParseMode;
#[cfg(feature = "duration")]
pub use duration::SuffixlessDurationPolicy;
#[cfg(feature = "duration")]
pub use duration::format_duration_exact;
#[cfg(feature = "duration")]
pub use duration::parse_duration_text;
pub use numeric::NumberRef;
pub use numeric::NumericComparisonPolicy;
