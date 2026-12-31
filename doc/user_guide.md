# Qubit Datatype User Guide

[中文用户手册](user_guide.zh_CN.md) · Applies to `qubit-datatype` ^0.18

This guide is for Rust application developers who must turn configuration,
protocol, or ingestion values into typed values while retaining explicit rules
for precision, accepted text, and resource use. It covers the crate's current
public API; see the [README](../README.md) for a capability overview and
[docs.rs](https://docs.rs/qubit-datatype) for API-level details.

## Purpose and audience

Use this crate when the source type is available only at runtime, when a schema
needs a stable type vocabulary, or when unlike numeric representations must be
compared without an implicit `f64` conversion. It is not a general-purpose
serialization framework, and it does not make unsupported source/target pairs
convertible.

The default feature set provides `DataType`, `DataTypeOf`, `NumberRef`, and
numeric comparison. Enable `duration` for Duration text and Serde adapters;
enable `converter` for runtime conversion. Rich-type features such as `time`,
`big-integer`, `big-decimal`, `url`, and `json` add their mappings, but require
`converter` to participate in conversion. `HashMap<String, String>` always has
the `StringMap` descriptor through `DataTypeOf`, even with default features;
the descriptor mapping is independent of `converter`. With `converter`, the
same-descriptor identity path is available; `converter,json` adds text parsing
and formatting paths. JSON conversion uses a strict token domain: negative
integers must fit `i64`, nonnegative integers must fit `u64`, and fractions or
exponents must be finite
as `f64`. `NumberOutOfRange` retains decoder coordinates. `InvalidJson` and
`NumberOutOfRange` columns count Unicode characters, while `Deserialize`
columns count UTF-8 bytes. JSON `Serialization` and budget failures have no
diagnostic. With
`serde_json/arbitrary_precision`, an already materialized `Value` such as
`1e400` can preserve identity, while text decoding and JSON encoding still
reject it.

## Conceptual model

`DataType` is the crate's stable runtime vocabulary, and `DataTypeOf` maps
supported Rust types to it. `DataConverter` holds a borrowed or owned runtime
source. A conversion combines that source with a `ConversionPolicy` (meaning)
and `ConversionLimits` (resource bounds). `ConversionSession` is optional: use
one only when several calls must share the same cumulative budget.

```text
runtime source ── DataConverter ── policy + limits ──> typed result
                                      │
                                      └─ optional shared ConversionSession
```

`DataConversionError` exposes a stable kind and type context, but deliberately
does not retain the source value. That makes it suitable to report for sources
such as environment variables without accidentally exposing their contents.

## Scenario: reading deployment settings

Assume a service receives `PORT=8080`, `ADMIN_ENABLED=yes`, and
`RETRY_DELAY=1500ms`. Success means it obtains a `u16`, a `bool`, and a
`Duration`; an invalid value must be rejected with a stable error classification
rather than being coerced invisibly.

### Installation and minimal configuration

Add the conversion and Duration APIs:

```toml
[dependencies]
qubit-datatype = { version = "^0.18", default-features = false, features = ["converter"] }
```

`converter` includes `duration`. For only `DataType` and `NumberRef`, use
`qubit-datatype = "^0.18"` without optional features.

### Core workflow

The strict policy is the default. It preserves whitespace and rejects precision-losing numeric and Duration conversions. Boolean literals default to `true` and `false`, matched using ASCII case folding; `case_sensitive` can be configured independently. Literal matches happen before length checks. An unmatched string is then checked against `numeric.max_text_bytes`, integer lexical syntax, and `BooleanNumericPolicy` (default `ZeroOrOne`). Thus `+01` is true, `-0` is false, and `2` returns `InvalidBoolean`; setting `BooleanNumericPolicy::Reject` makes the accepted forms literal-only. An overlong unmatched string returns a `NumericTextBytes` limit error before integer parsing. Errors report type and resource context without retaining
the source value.

<!-- rust-example-test: deployment -->
```rust
use std::time::Duration;

use qubit_datatype::{ConversionLimits, ConversionPolicy, DataConversionError, DataConverter};

fn main() -> Result<(), DataConversionError> {
    let policy = ConversionPolicy::env_friendly();
    let limits = ConversionLimits::default();

    let port = DataConverter::from("8080").to_with::<u16>(&policy, &limits)?;
    let admin = DataConverter::from(" yes ").to_with::<bool>(&policy, &limits)?;
    let retry = DataConverter::from("1500ms").to_with::<Duration>(&policy, &limits)?;

    assert_eq!(port, 8080);
    assert!(admin);
    assert_eq!(retry, Duration::from_millis(1500));
    Ok(())
}
```

The result is observable: the values have their requested Rust types, and no
conversion rule was selected implicitly. For repeated independent conversions,
calling `to_with` is sufficient because each call creates a fresh session.

### Profiles and numeric text syntax

Conversion profiles select normalization and conversion behavior, such as
trimming text or allowing a precision-losing conversion. They do not impose one
shared lexer on every target type. The converter accepts these listed
`BigDecimal` underscore spellings under all three profiles: `"12_34"`,
`"1__2"`, `"12_"`, and `"1_2.5"`. This compatibility claim is limited to
those forms; direct parsing by the `BigDecimal` dependency may accept other
spellings that the converter rejects. The same listed text is invalid integer
syntax for fixed-width integer targets and `BigInt`, so those targets return
`InvalidSyntax`.

In decimal mantissas, a sign may appear only as the first character of the
whole mantissa: `"-.5"` is valid, but `".-1"` is rejected. Exponent signs
follow exponent syntax, so `"1e-2"` and `"1e+2"` are valid. These rules hold
across the strict, lossy, and environment-friendly profiles; normalization
such as trimming does not move a sign into a valid position.

This target-specific behavior preserves the listed `BigDecimal` parser
compatibility while keeping integer syntax explicit. Choosing `lossy()` or
`env_friendly()` does not change which numeric spellings each target parser
accepts.

### Bound numeric conversion resources

`NumericConversionLimits` applies each limit at a specific conversion stage:

| Limit | Applies when |
| --- | --- |
| `max_text_bytes` | Parsing numeric text, after configured string normalization; the count is UTF-8 bytes. |
| `max_big_integer_digits` | Materializing a `BigInt` result; leading zeros and a zero result do not consume the digit budget. |
| `max_big_decimal_coefficient_digits` | Converting to a `BigDecimal`, including copying an existing value to that target. |
| `max_big_decimal_scale_magnitude` | Converting to a `BigDecimal`, including copying an existing value to that target. |

For example, when an application accepts integer text as `BigInt`, configure the
`converter` and `big-integer` features and set both the text and result limits:

```toml
[dependencies]
qubit-datatype = { version = "^0.18", default-features = false, features = ["converter", "big-integer"] }
num-bigint = "0.4"
```

The following complete example accepts the three-digit result `999` and rejects
`1000` because its materialized `BigInt` result has four digits. The input text
limit is set higher than either input so the rejection identifies the result
digit limit:

<!-- rust-example-test: big-integer-limits -->
```rust
use num_bigint::BigInt;
use qubit_datatype::{
    ConversionLimits, ConversionPolicy, ConversionResource, DataConverter,
    NumericConversionLimits,
};

fn main() {
    let numeric = NumericConversionLimits::builder()
        .max_text_bytes(64)
        .max_big_integer_digits(3)
        .build();
    let limits = ConversionLimits::builder().numeric_limits(numeric).build();
    let policy = ConversionPolicy::strict();
    assert_eq!(
        DataConverter::from("999").to_with::<BigInt>(&policy, &limits),
        Ok(BigInt::from(999_u16)),
    );
    let error = DataConverter::from("1000")
        .to_with::<BigInt>(&policy, &limits)
        .expect_err("four result digits exceed the configured maximum");
    assert_eq!(error.resource(), Some(ConversionResource::BigIntegerDigits));
    assert_eq!(error.configured_limit(), Some(3));
}
```

These limits do not cap every temporary allocation while converting an
already-materialized number. For example, converting an existing `BigDecimal`
to a float may format its full coefficient as parser input; the coefficient
and scale limits apply when `BigDecimal` is the target, not to all work on an
existing value. If a stronger resource boundary is required, constrain
untrusted number representations at the application's input or deserialization
boundary. `NumberRef` comparisons are also independent of conversion sessions
and their budgets; see [Compare mixed numeric values](#compare-mixed-numeric-values).

For the detailed contract of each setter and its target stage, see the
[`NumericConversionLimits` API documentation](https://docs.rs/qubit-datatype/0.18.0/qubit_datatype/struct.NumericConversionLimits.html).

## Advanced usage

### Read a deployment port list

For a scalar setting such as `PORTS=8080,, 8443;9000`, configure splitting,
delimiters, trimming, and empty-item handling explicitly. The
[`deployment_lists` example](../examples/deployment_lists.rs) is runnable with
`cargo run --example deployment_lists --features converter` and exercises the
same calls below:

```rust
use qubit_datatype::{
    CollectionConversionPolicy, ConversionLimits, ConversionPolicy,
    DataConversionErrorKind, EmptyItemPolicy, ScalarStringDataConverters,
};

let collection = CollectionConversionPolicy::builder()
    .split_scalar_strings(true)
    .delimiters([',', ';'])
    .trim_items(true)
    .empty_item_policy(EmptyItemPolicy::Skip)
    .build();
let policy = ConversionPolicy::builder().collection_policy(collection).build();
let limits = ConversionLimits::default();
let ports = ScalarStringDataConverters::from("8080,, 8443;9000")
    .to_vec_with::<u16>(&policy, &limits)
    .expect("all configured ports should be valid");
assert_eq!(ports, vec![8080, 8443, 9000]);

let error = ScalarStringDataConverters::from("8080,,bad")
    .to_vec_with::<u16>(&policy, &limits)
    .expect_err("the third item is invalid");
assert_eq!(error.source_index(), 2);
assert_eq!(error.conversion_error().kind(), DataConversionErrorKind::InvalidValue);
assert_eq!(
    ScalarStringDataConverters::from("8080,,bad").to_first_with::<u16>(&policy, &limits)
        .expect("the first item is valid"),
    8080,
);
```

`source_index()` is zero-based in the original input. Skipping the empty item
does not renumber `bad`, so its index remains `2`. `to_first_with` admits the
complete raw scalar against its single-source and cumulative input-byte limits
before scanning. An overlong tail rejects the full source before any entry is
charged. For `to_vec_with`, that whole-source admission failure is reported at
index `0`; it occurs before scanning or charging entries. Once scanning starts,
split and conversion failures report the original zero-based entry index. After
admission, `to_first_with` stops at the first retained item and does not
validate unvisited trailing items; use `to_vec_with` when the entire setting
must be valid before applying it. For an already materialized list, use
`DataConverters` instead of splitting each string element again.

When several conversions belong to one operation, reuse one
`ConversionSession`. The example sets a two-item operation limit, attempts a
three-port list, and observes `ConversionResource::Items` at source index `2`.
The complete scalar source is admitted for its byte budget first, then item
budget is charged as items are visited. A failed conversion does not refund
input bytes or entries already charged. If a later item's output exceeds its
limit, the successful prefix is dropped but its committed output charge
remains; the failed sub-operation's staged accounting is rolled back. Apply
a deployment update only after the full-list conversion succeeds; on rejection,
report its index and error kind,
not the original configuration value, which may contain a secret.

At the lower-level iterator boundary, `ScalarItems` remains usable after a
rejected empty item, while its item-limit error exhausts that iterator.
`AdmittedScalarSource::next_item` exhausts its source after any splitting or
item-admission error; a later target-conversion error does not itself exhaust
the source. Ordinary applications can use `ScalarStringDataConverters` and
leave these lower-level iteration details to the adapter.

### Share a budget across a logical operation

Build a `ConversionSession` when a whole request, rather than each field,
needs one cumulative item or byte budget. The next example permits two admitted
items and rejects the third.

```rust
use qubit_datatype::{
    ConversionLimits, ConversionOperationLimits, ConversionPolicy,
    ConversionSession, DataConversionError, DataConverter,
};

fn main() -> Result<(), DataConversionError> {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .operation_limits(ConversionOperationLimits::builder().max_items(2).build())
        .build();
    let mut session = ConversionSession::new(&policy, &limits);

    assert_eq!(DataConverter::from("1").to_in::<u16>(&mut session)?, 1);
    assert_eq!(DataConverter::from("2").to_in::<u16>(&mut session)?, 2);
    assert!(DataConverter::from("3").to_in::<u16>(&mut session).is_err());
    Ok(())
}
```

An attempt that has passed the item-budget check retains that item charge if
an input check or target conversion later fails. Successfully charged input
bytes are retained too. A failed item-budget check adds no item. A failed
individual input-byte charge adds no bytes, but does not undo the item charge
that preceded it. Built-in `String` conversions and custom targets that use
`AdmittedConversion::write_string` count the rendered string's UTF-8 bytes.
With the `json` feature, `AdmittedConversion::encode_json` also charges the actual
encoded JSON bytes, including formatting and escaping. Each output operation
commits its bytes on success; a later failure in a custom target does not undo
an earlier successful output operation. Other output a custom target produces
is not automatically counted, and this budget does not bound all temporary
allocations. Other input, item, and structured budgets keep their existing
rules. Use the session's `*_used`, `*_remaining`, and `*_limit` accessors when
you need to observe the budget. `ConversionSession` is an operation-level
owner: custom targets do not receive it directly.

### Extend a target type safely

Implement `DataConversionTarget` for a downstream newtype. The converter gives
the implementation an `AdmittedConversion` containing the exact source value
and the already-bound policy, limits, session, and error context. This value is
created by the framework, so the target does not implement an input wrapper or
perform top-level admission itself.

```rust
use qubit_datatype::{
    AdmittedConversion, DataConversionError, DataConversionTarget, DataConverter,
    DataType, DataTypeOf,
};

struct Port(u16);

impl DataTypeOf for Port {
    const DATA_TYPE: DataType = DataType::UInt16;
}

impl DataConversionTarget for Port {
    fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError> {
        input.convert::<u16>().map(Self)
    }
}

fn main() -> Result<(), DataConversionError> {
    assert_eq!(DataConverter::from("8080").to::<Port>()?.0, 8080);
    Ok(())
}
```

The exact extension signature is
`fn convert(input: AdmittedConversion<'_, '_, '_>) -> Result<Self, DataConversionError>`.
The safe delegation method is
`AdmittedConversion::convert<T>(self) -> Result<T, DataConversionError>` where
`T: DataConversionTarget`; it rejects a descriptor mismatch before the delegated
target runs. Both signatures and the same-descriptor guard are already present
in the published v0.15.5 API, as confirmed against this candidate. This
historical decision is not a new 0.15-to-0.16 migration item. The separate
temporal changes are covered in [Migrate temporal code from 0.15](#migrate-temporal-code-from-015).

`input.convert::<u16>()` consumes the admitted wrapper and delegates the same
source; it does not create a second top-level conversion. The wrapper also
provides `from_type()`, `to_type()`, `source()`, JSON helpers (with `json`), and
transactional `write_string`. The old unsafe delegation methods are no longer
part of the API, and raw admission/accounting operations remain internal.

For a materialized `Json` source targeted as `Json`, and a `StringMap` source
targeted as `Json` or `StringMap`, the framework has already admitted and
charged the original structure before calling the target. The matching
delegations are `Json` and `StringMap` to `serde_json::Value`, and `StringMap`
to `HashMap<String, String>`. Delegating that same source does not repeat its
top-level admission or original-value structural charge. This applies only to
the same source value; destination work actually performed still follows its
existing accounting rules. In particular, `decode_json()` charges the decoded
structure and payload as part of decoding, `encode_json()` charges its encoded
value and output, and `account_json_value()` charges a materialized value as
part of that helper call. The accounting helper commits only on success, while
successful decode charges remain if later target work fails. These structural
node and payload budgets are separate from source text bytes and from the
top-level item budget.

`encode_json()` charges the encoded value's structure and actual UTF-8 output
bytes only when encoding succeeds. If a custom target later returns an error,
those successful helper charges remain in the shared session. Check the
session's structured-node, structured-payload, and output-byte counters when
diagnosing a limit failure.

Delegation is limited to a target whose `DataType` matches the outer target bound
to this context. A different descriptor is rejected with `Unsupported` before
the delegated target runs; the error retains the original source and the outer
target type. The top-level item and successfully charged input bytes remain
used, but the rejected delegation adds no further charges and does not roll
back those earlier charges.

Cross-descriptor delegation returns `Unsupported` before the delegated target
runs. If the newtype only adds a domain constraint, give it the wrapped type's
`DataType`, delegate, then check the domain rule. For genuinely different semantics, implement the range check and
mapping from `source()` in the custom target and use the existing budget helpers
for output. Do not create another session to avoid cumulative limits.

### Compare mixed numeric values

Choose `NumericComparisonPolicy::Exact` for validation, storage, deterministic
ordering, and keys. Reject or handle NaN before sorting or building ordered keys,
because NaN has no ordering. `Approximate` is only for pairwise IEEE-style comparison:
across mixed representations it can be non-transitive, so do not use it to
implement `Ord`, sort or group values, or create ordered-map/set keys.

```rust
use std::cmp::Ordering;

use qubit_datatype::{NumberRef, NumericComparisonPolicy};

fn main() {
    let integer = NumberRef::from((1_u64 << 53) + 1);
    let float = NumberRef::from((1_u64 << 53) as f64);
    assert_eq!(
        integer.compare(float, NumericComparisonPolicy::Exact),
        Some(Ordering::Greater),
    );
}
```

NaN is unordered and signed zeroes compare equal. Remove or explicitly handle NaN before sorting, even with `Exact`.

Fixed-width comparisons need no heap allocation. Some paths involving
`BigInt` or `BigDecimal` may clone coefficients or construct exact rational or
decimal values, so their cost can grow with the number representation; some
large-number pairs have direct comparison paths. `ConversionLimits` and
`ConversionSession` govern conversions and do not budget this independent
comparison. If numbers come from untrusted input, bound their representation
size at the input boundary.

For approximate comparison, positive-scale `BigDecimal` values use correctly
rounded decimal-to-binary64 parsing after conservative overflow and tiny-value
preflight. This preserves low coefficient digits at rounding boundaries;
tiny projections may become signed zero, while overflow falls back to exact
comparison. Negative-scale decimals retain the bounded integer projection.
This projection affects approximate comparison only, not strict conversion.

### Handle Duration text output near the upper range

`Duration` to `String` output is rounded in the configured output unit. With
`DurationRoundingPolicy::HalfUp`, the rounded count must still describe a value
no greater than `Duration::MAX`; otherwise the converter returns
`OutOfRange`. This check differs from Duration-to-integer conversion, which
uses the requested integer type's representable range. It also differs from
the Serde `duration_millis_with_unit` adapter: that adapter saturates its
serialized millisecond count, while runtime conversion reports the range error.

```rust
use std::time::Duration;

use qubit_datatype::{
    ConversionLimits, ConversionPolicy, DataConverter, DurationConversionPolicy,
    DurationRoundingPolicy, DurationUnit,
};

fn main() {
    let limits = ConversionLimits::default();
    assert!(DataConverter::from(Duration::MAX)
        .to_with::<String>(&ConversionPolicy::lossy(), &limits)
        .is_err());

    let near_max = Duration::new(u64::MAX, 999_000_000);
    let nanos = ConversionPolicy::builder()
        .duration_policy(
            DurationConversionPolicy::builder()
                .output_unit(DurationUnit::Nanoseconds)
                .rounding_policy(DurationRoundingPolicy::HalfUp)
                .build(),
        )
        .build();
    let text = DataConverter::from(near_max).to_with::<String>(&nanos, &limits).unwrap();
    assert_eq!(
        DataConverter::from(text.as_str()).to_with::<Duration>(&nanos, &limits),
        Ok(near_max),
    );
}
```

The first conversion fails because the lossy profile selects milliseconds and
the rounded `Duration::MAX` count would exceed the Duration range. The second
uses nanoseconds, so the near-maximum value round-trips in that same unit.

### Parse standalone Duration text

When runtime conversion is unnecessary, enable `duration` and call the
lightweight text API. Default options reject a suffixless input and use strict
unit spellings.

```rust
use std::time::Duration;

use qubit_datatype::{parse_duration_text, DurationTextOptions};

fn main() -> Result<(), qubit_datatype::DurationParseError> {
    let value = parse_duration_text("1500ms", &DurationTextOptions::default())?;
    assert_eq!(value, Duration::from_millis(1500));
    assert!(parse_duration_text("1500", &DurationTextOptions::default()).is_err());
    Ok(())
}
```

Strict mode accepts `us`, `µs`, and `μs` for microseconds. It rejects the
lenient-only minute alias `m`; canonical output uses `µs` and `min`.

For Serde fields, select the adapter from the wire contract:

| Adapter | Representation | Precision and range |
| --- | --- | --- |
| `duration_millis` | JSON number | Half-up to milliseconds; errors if the rounded result exceeds `u64::MAX` milliseconds |
| `duration_millis_with_unit` | `"<integer>ms"` | Half-up to milliseconds; serialization saturates at `18446744073709551615999ms`, while deserialization rejects values outside `Duration` range |
| `duration_millis_with_unit_exact` | `"<integer>ms"` | Rejects submillisecond values; whole-millisecond range follows `Duration`, without a `u64` millisecond cap |
| `duration_with_unit` | Canonical unit string | Exact, with no rounding or saturation |

These examples need only the `duration` feature; they do not require `converter`.
Add direct dependencies on Serde derive and `serde_json`:

```toml
[dependencies]
qubit-datatype = { version = "^0.18", default-features = false, features = ["duration"] }
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
```

<!-- rust-example-test: duration-serde -->
```rust
use std::time::Duration;
use serde::Serialize;

#[derive(Serialize)]
struct NumericDelay {
    #[serde(with = "qubit_datatype::serde::duration_millis")]
    delay: Duration,
}

#[derive(Serialize)]
struct TextDelay {
    #[serde(with = "qubit_datatype::serde::duration_millis_with_unit")]
    delay: Duration,
}

#[derive(Serialize)]
struct ExactDelay {
    #[serde(with = "qubit_datatype::serde::duration_millis_with_unit_exact")]
    delay: Duration,
}

fn main() {
    let rounded = NumericDelay { delay: Duration::from_micros(1_500) };
    assert_eq!(serde_json::to_value(&rounded).unwrap(), serde_json::json!({"delay": 2}));
    let inexact = ExactDelay { delay: Duration::from_micros(1_500) };
    assert!(serde_json::to_string(&inexact).is_err());
    let exact = ExactDelay { delay: Duration::from_millis(2) };
    assert_eq!(serde_json::to_value(&exact).unwrap(), serde_json::json!({"delay": "2ms"}));
    assert!(serde_json::to_string(&NumericDelay { delay: Duration::MAX }).is_err());
    assert_eq!(
        serde_json::to_value(&TextDelay { delay: Duration::MAX }).unwrap(),
        serde_json::json!({"delay": "18446744073709551615999ms"}),
    );
}
```

### Bound structured input

When configuration or protocol input contains nested JSON, use
`StructuredConversionLimits` to bound each value before it is materialized.
Depth counts the root as one. Sequence and map maxima count direct children
separately for each container, rather than summing all entries in the tree.
The cumulative `max_structured_nodes` operation limit is a separate session
budget.

`max_text_bytes` bounds normalized source text on supported text conversion
paths. It is not a per-string limit for an already materialized JSON value.
The reusable `value()` template also carries a string-byte limit with the same
maximum, which consumers that apply the template directly enforce. Built-in
conversion sessions select its structure limits and add cumulative node and
payload budgets; they do not apply its string-byte limit. The template is not
a snapshot of a session's effective budgets.

When a custom target calls `AdmittedConversion::decode_json`, the helper also
checks the exact bytes passed to it against `max_text_bytes`, including any
whitespace. It does not normalize the input or admit it again. If this check
rejects the text, the already charged item and source bytes remain charged, and
no structured or output bytes are added. Built-in text-to-JSON conversion
continues to check its normalized source text before decoding.

This example requires the `json` feature in addition to `converter`, and a direct dependency on `serde_json`. Use the following dependency configuration:

```toml
[dependencies]
qubit-datatype = { version = "^0.18", default-features = false, features = ["converter", "json"] }
serde_json = "1.0"
```

Built-in String-to-`Value` conversion checks normalized text bytes, admits
root-counted structure, then uses a dedicated last-wins materializer limited
to 127 open containers. Root depth counts the scalar or container as one.
Thus 127 containers followed by a scalar succeed at depth 128; an empty
terminal container at that same depth tries to open the 128th container and
reports `Deserialize`. Depth 129 with a terminal scalar is rejected first as
`StructuredDepth` under the default `max_depth` 128; a larger structural limit
reveals the text decoder boundary. Generic typed decoding and an already
materialized `Value` do not use this built-in text limit:

<!-- rust-example-test: structured-depth -->
```rust
use qubit_datatype::{
    ConversionLimits, ConversionPolicy, ConversionResource, DataConverter,
    StructuredConversionLimits,
};

fn nested_array_text(depth: usize) -> String {
    format!("{}0{}", "[".repeat(depth - 1), "]".repeat(depth - 1))
}

let policy = ConversionPolicy::strict();
let depth_128 = nested_array_text(128);
assert!(DataConverter::from(depth_128.as_str())
    .to_with::<serde_json::Value>(&policy, &ConversionLimits::default())
    .is_ok());
let depth_129 = nested_array_text(129);
let default_error = DataConverter::from(depth_129.as_str())
    .to_with::<serde_json::Value>(&policy, &ConversionLimits::default())
    .expect_err("default root-counted structure depth is 128");
assert_eq!(default_error.resource(), Some(ConversionResource::StructuredDepth));
let extended = ConversionLimits::builder()
    .structured_limits(StructuredConversionLimits::builder().max_depth(150).build())
    .build();
let text_error = DataConverter::from(depth_129.as_str())
    .to_with::<serde_json::Value>(&policy, &extended)
    .expect_err("the built-in text container limit is reached");
assert_eq!(text_error.json_diagnostic().unwrap().category(),
    qubit_datatype::JsonConversionErrorCategory::Deserialize);
let depth_128_empty_container = format!("{}[]{}", "[".repeat(127), "]".repeat(127));
let empty_error = DataConverter::from(depth_128_empty_container.as_str())
    .to_with::<serde_json::Value>(&policy, &extended)
    .expect_err("the empty terminal container opens the 128th container");
assert_eq!(empty_error.json_diagnostic().unwrap().category(),
    qubit_datatype::JsonConversionErrorCategory::Deserialize);
let materialized = (1..129).fold(serde_json::Value::Null, |value, _|
    serde_json::Value::Array(vec![value]));
assert!(DataConverter::from(&materialized)
    .to_with::<serde_json::Value>(&policy, &extended)
    .is_ok());
```
```rust
use qubit_datatype::{
    ConversionLimits, ConversionPolicy, ConversionResource, DataConverter,
    StructuredConversionLimits,
};

fn main() {
    let policy = ConversionPolicy::strict();
    let limits = ConversionLimits::builder()
        .structured_limits(
            StructuredConversionLimits::builder()
                .max_depth(3)
                .max_sequence_items(2)
                .max_map_entries(1)
                .build(),
        )
        .build();
    let value = DataConverter::from("[[1],[2]]")
        .to_with::<serde_json::Value>(&policy, &limits)
        .expect("the nested value fits depth three");
    assert_eq!(value, serde_json::json!([[1], [2]]));

    let zero_items = ConversionLimits::builder()
        .structured_limits(StructuredConversionLimits::builder().max_sequence_items(0).build())
        .build();
    assert!(DataConverter::from("[]")
        .to_with::<serde_json::Value>(&policy, &zero_items)
        .is_ok());
    let error = DataConverter::from("[1]")
        .to_with::<serde_json::Value>(&policy, &zero_items)
        .expect_err("a zero item limit rejects a non-empty sequence");
    assert_eq!(error.resource(), Some(ConversionResource::SequenceItems));
}
```

The same checks apply when the source is already a materialized
`serde_json::Value`. A zero depth limit rejects even a root scalar because its
depth is one; zero sequence or map limits accept only empty containers.

The built-in String-to-`Value` text path checks normalized text bytes, performs
root-counted structural admission, then uses its dedicated last-wins
materializer, which allows at most 127 open containers. Structural depth counts
the root as one. Therefore 127 containers followed by a scalar reach depth 128
successfully, while an empty terminal container at the same depth attempts to
open container 128 and reports `Deserialize`. The default structural limit
rejects depth 129 first; with a limit of 150, depth-129 text reaches the text
decoder boundary, while an already materialized depth-129 value passes
admission. Depth 151 is rejected structurally. Generic typed decoding and
custom `AdmittedConversion::decode_json` use the requested Serde type and do
not use this built-in materializer limit; the custom helper decodes the bytes
it receives after structural admission.

Built-in JSON text to `serde_json::Value` uses a dedicated last-wins
materializer. It preserves literal keys, including backend-looking names, and
keeps the last value for duplicate keys. This behavior is separate from generic
`AdmittedConversion::decode_json::<T>`, which remains typed Serde
deserialization using `T`'s implementation. String-to-`StringMap` uses a
separate `StringMapVisitor` that checks each key while reading and rejects
duplicates before materialization erases repeated-key information. `Value`
accepts arrays and objects with non-string values, while `StringMap` accepts
only objects with unique keys and string values. Shape and duplicate failures
are `InvalidValue` errors with a `Deserialize` JSON diagnostic.

Number tokens outside the strict `serde_json::Number` domain, including an
out-of-range integer or `1e400`, produce the value-free
`NumberOutOfRange` diagnostic. Syntax errors remain `InvalidJson`; resource
failures remain `LimitExceeded` without a JSON diagnostic. Available line and
column data are retained, while input values, keys, and backend error text are
not exposed. `InvalidJson` and `NumberOutOfRange` columns count Unicode
characters; `Deserialize` columns count UTF-8 bytes. JSON `Serialization`
failures and budget errors have no diagnostic.

Decode accounting is transactional for the current value. A failed decode of
`[0,1]` under a two-node limit rolls back its staged nodes, leaving room for a
later decode. A successful decode of `[0]` commits its two nodes; if custom
target work then fails, those charges remain. In both outcomes the top-level
item and source-byte charges remain. After conversion returns a bare
`serde_json::Value`, recursive caller operations such as clone and drop are
outside conversion-session accounting and stack guarantees.

### Control policy builder order

Group setters such as `string_policy` replace the whole policy group. Leaf
setters such as `blank_string_policy` update one field in the current group.
Calls take effect in order, so a later group setter resets an earlier leaf
override:

`BooleanConversionPolicy`'s builder collects literal lists and scalar settings
and validates their final combination at `build()`. Its result therefore does
not depend on whether `case_sensitive` or a literal setter is called first.
Repeated settings of the same scalar field use the last value. This does not
change the replacement behavior of group setters such as `string_policy`.

```rust
use qubit_datatype::{
    BlankStringPolicy, CollectionConversionPolicy, ConversionPolicy,
    EmptyItemPolicy, StringConversionPolicy,
};

fn main() {
    let leaf_last = ConversionPolicy::builder()
        .string_policy(StringConversionPolicy::default())
        .blank_string_policy(BlankStringPolicy::Reject)
        .build();
    assert_eq!(leaf_last.string().blank_string_policy(), BlankStringPolicy::Reject);

    let group_last = ConversionPolicy::builder()
        .blank_string_policy(BlankStringPolicy::Reject)
        .string_policy(StringConversionPolicy::default())
        .build();
    assert_eq!(group_last.string().blank_string_policy(), BlankStringPolicy::Preserve);

    let collection = ConversionPolicy::builder()
        .empty_item_policy(EmptyItemPolicy::Reject)
        .collection_policy(CollectionConversionPolicy::default())
        .build();
    assert_eq!(collection.collection().empty_item_policy(), EmptyItemPolicy::Keep);
}
```

### Temporal text forms

| Target | Accepted text form |
| --- | --- |
| `Date` | `YYYY-MM-DD` |
| `Time` | `HH:MM:SS[.fraction]` |
| `PrimitiveDateTime` | `YYYY-MM-DDTHH:MM:SS[.fraction]`, uppercase `T`, no offset |
| `Instant` (`UtcDateTime`) | Date and clock separated by `T`, `t`, or one ASCII space, followed by explicit `Z/z` or `±HH:MM` offset |

For example, `2024-06-15 12:30:45` is accepted as an `Instant` only with an explicit offset (for example `2024-06-15 12:30:45Z`), but rejected as a `PrimitiveDateTime`; use uppercase `T` there. Canonical string output for `Date` and `PrimitiveDateTime` requires a year in `0000..=9999`; Instant output is UTC and keeps `+00:00`. Converting an already constructed temporal value to its identical type preserves identity and does not apply the text year restriction.

### Parse Instant text precisely

Enable `time` to add the temporal type mappings; enable both `converter` and
`time` to parse text into them. The `Instant` contract accepts `T`, `t`, or one
ASCII space between the date and clock, followed by an explicit `Z/z` or
`±HH:MM` offset. It accepts one through nine fractional digits. Every profile
rejects malformed delimiters, leap seconds, and excess fractional digits,
including trailing zeroes. These syntax failures have the stable
`InvalidSyntax` reason. For example, `.123456789Z` is accepted but
`.1234567890Z` is rejected. UTC normalization that crosses the year range
`0000..=9999` returns `OutOfRange`, even when `time/large-dates` is enabled.
Apply domain-specific rounding before conversion, or pass an already
constructed `UtcDateTime`.

### Migrate temporal code from 0.15

Version 0.16 replaced `chrono` temporal types with the `time` types `Date`,
`Time`, `PrimitiveDateTime`, and `UtcDateTime`. Update imports and direct type
annotations accordingly. Enabling `time` alone provides type mappings;
`converter,time` enables textual and runtime conversion.

Formatting is also observable: fractional output omits insignificant trailing
zeroes, while Instant output retains the explicit `+00:00` suffix. For example,
a 120 millisecond `Time` formats as `12:30:45.12`; a 123400 microsecond value
formats as `.1234`, and nanoseconds retain up to nine significant digits.
Review snapshots, serialized text, and cache keys that depended on 0.15 output.

## Errors and diagnostics

Handle `DataConversionError` by its stable `DataConversionErrorKind`, not by
formatting an error message. The main kinds are `Missing`, `EmptyCollection`,
`Unsupported`, `InvalidValue`, and `LimitExceeded`; `Quantity` reports that a
native measurement could not fit the configured resource quantity.

```rust
use qubit_datatype::{DataConversionErrorKind, DataConverter};

fn main() {
    let error = DataConverter::from("3.9").to::<i32>().unwrap_err();
    assert_eq!(error.kind(), DataConversionErrorKind::InvalidValue);
}
```

For an invalid value, inspect `reason()` when the caller needs a stable reason.
For a limit failure, inspect `resource()`, `configured_limit()`,
`observed_lower_bound()`, `used()`, `remaining()`, and `requested()` as
applicable. Batch APIs return `DataListConversionError`, which retains the
original `source_index` alongside the conversion error.

When a JSON decoder failure has diagnostic metadata, `json_diagnostic()`
returns it without changing the general `InvalidValue` classification. Its
`category()` is one of `Read`, `EmptyInput`, `InvalidUtf8`, `InvalidJson`,
`UnexpectedTopLevel`, `Deserialize`, or `NumberOutOfRange`. The strict number
domain is negative integer `i64`, nonnegative integer `u64`, and finite `f64`
fractions/exponents. Both the value-free category and available coordinates
are retained. Under `serde_json/arbitrary_precision`, an already materialized
`1e400` value can preserve identity, but built-in text decoding and JSON text
encoding reject it. This example uses the `converter` and
`json` features and a direct `serde_json` dependency, as shown in [Bound
structured input](#bound-structured-input):

<!-- rust-example-test: json-diagnostics -->
```rust
use qubit_datatype::{DataConverter, JsonConversionErrorCategory};

let error = DataConverter::from("{\n@}")
    .to::<serde_json::Value>()
    .unwrap_err();
let diagnostic = error.json_diagnostic().expect("JSON diagnostic");
assert_eq!(diagnostic.category(), JsonConversionErrorCategory::InvalidJson);
assert_eq!(diagnostic.line(), Some(2));
assert_eq!(diagnostic.column(), Some(1));
```

The fixed malformed JSON input above is a known decode failure, so its
`json_diagnostic()` result is present. `Some` means a decode failure has
diagnostic metadata. Resource-limit refusals return `None` because they are
`LimitExceeded` errors, and JSON serialization failures also return `None`.
The line number is one-based. Coordinates refer to the text passed to the
decoder, which may be normalized text. `InvalidJson` and `NumberOutOfRange`
columns count Unicode characters; `Deserialize` columns count UTF-8 bytes. A
decoder may omit either coordinate, so neither coordinate is guaranteed for
every category or entry point; an omitted coordinate is `None`. The diagnostic stores no input value,
object key, or backend message. Budget failures remain `LimitExceeded` errors
and have no JSON diagnostic. Adding this metadata does not change public error
equality: diagnostics are not part of `DataConversionError` equality.

`requested()` describes the rejected cumulative request. It may be a
conservative minimum reservation or one formatter write, rather than the exact
final text size. Resource failures also expose their underlying cause through
`std::error::Error::source`; use the stable accessors for classification.

For custom scalar-list adapters, call
`session.admit_scalar_string_source(text)` and use the returned
`AdmittedScalarSource::next_item` to borrow one admitted item at a time.
Consume each item with `convert` or `convert_with_session`. This preserves
original indices and charges the full source bytes exactly once, while unvisited
items are not scanned. Splitting and item-admission errors exhaust the source.

## Troubleshooting

| Symptom | Check | Resolution |
| --- | --- | --- |
| `Unsupported` | The built-in capability matrix covers built-in targets only; check the feature set and pair. Session item admission precedes dispatch. Built-in adapters skip the matrix check for `Unset` and return `Missing`. | Enable `converter` and the matching rich-type feature, choose a built-in supported target, or implement a custom `DataConversionTarget` for an additional pair. |
| `InvalidValue` for `" 42 "` | The strict profile does not trim | Use an explicit policy such as `ConversionPolicy::env_friendly()` only when trimming is intended. |
| Integer conversion rejects `"3.9"` | Strict numeric rules preserve precision | Keep the rejection or select `ConversionPolicy::lossy()` deliberately. |
| `LimitExceeded` | Per-value and session limits | Increase the relevant documented limit only after deciding the input is trustworthy. |
| Duration text is rejected | Suffix and parse mode | Supply a canonical suffix such as `ms`; use a configured policy only for a known external format. |

## Limitations and best practices

- Do not treat `DataType` spellings as disposable: lowercase strings exposed by
  `as_str`, accepted by Serde, and listed by `DataType::ALL` are a compatibility
  surface.
- `isize` and `usize` have no `DataTypeOf` mapping because their representation
  depends on the target platform.
- Keep semantic policy separate from resource limits. Policies decide what is
  acceptable; limits bound text, collections, structured input, and sessions.
- Errors retain type context but not source text. Log source values only under
  the calling application's own secret-handling policy.

## Further reading

- [README](../README.md)
- [中文用户手册](user_guide.zh_CN.md)
- [API documentation on docs.rs](https://docs.rs/qubit-datatype)
