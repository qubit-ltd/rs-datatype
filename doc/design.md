# Conversion execution boundary

## Problem

`ConversionSession` owns cumulative policy and resource accounting. Passing it
to every `DataConversionTarget` also gave downstream targets raw operations
that could charge an arbitrary type pair, repeat an admission, or omit one.
Those mistakes are easy to compile and difficult to audit from a caller.

## Decision

The public target-extension boundary is `AdmittedConversion<'_, '_, '_>`.
Its exact target signature is `fn convert(input: AdmittedConversion<'_, '_, '_>)
-> Result<Self, DataConversionError>`, and safe delegation is
`AdmittedConversion::convert<T>(self) -> Result<T, DataConversionError>`
where `T: DataConversionTarget`; the method rejects a different target
descriptor before invoking it.
`DataConverter` admits the top-level item and input exactly once, creates a
context bound to the runtime source and requested target types, wraps it in an
`AdmittedConversion`, and invokes the target. An `AdmittedScalarItem` follows
the same rule after its one-use token is consumed.

The downstream target receives the public `AdmittedConversion` wrapper, not
the internal `ConversionContext`. The wrapper exposes `source()`, `from_type()`,
`to_type()`, `unsupported()`, same-descriptor consuming `convert()`, JSON
`decode_json()`, `account_json_value()`, and `encode_json()` when `json` is
enabled, plus transactional `write_string()`. These operations retain the
policy and cumulative session budget selected by the framework. The internal
context additionally provides direct `policy()` and `limits()` accessors and
JSON `decode_json_seed()`; downstream targets cannot call those context methods.

`ConversionSession` remains public for construction, reuse, scalar-item
admission, configuration, and cumulative usage observation. Its raw byte and
structured-accounting primitives are crate-private.

Scalar collection adapters first call `admit_scalar_string_source`, which
charges the entire input and returns an `AdmittedScalarSource`. That object
borrows the session and lazily lends one-use `AdmittedScalarItem` tokens from
the exact charged text. It preserves pre-filter source indices and never
allocates item strings. Splitting/admission failures exhaust the source;
early consumer termination leaves the unvisited tail unscanned. No public
entry point admits arbitrary replacement item sources independently of their
source-byte charge.

`StructuredConversionLimits::value()` is a reusable value-limit template:
its string-byte limit matches `max_text_bytes`, and direct template consumers
enforce it. Built-in conversion sessions select the template's structure
limits and add cumulative operation budgets without applying that string-byte
limit. `BooleanConversionPolicyBuilder` keeps unvalidated fields until
`build()` validates their final combination, so its result does not depend on
setter order.

StringMap-to-String checks the known entry count against
`max_map_entries_limit()` before JSON encoding collects or sorts entries. This
length preflight is non-billable: it does not visit entries or change cumulative
structure, input, or output usage. When this entry-count limit and another
serialization limit would both reject the conversion, `MapEntries` takes
precedence. A successful preflight continues through the existing transactional
JSON encoder and retains canonical key ordering and its budget behavior.
StringMap structural admission likewise checks the root object before its
entries. It first visits the source order transactionally; if that fails, it
replays entries canonically using a fixed eight-entry lexicographic prefix.
After the prefix, it selects successive ordered windows of 8, 16, 32, and
doubling capacities, each capped by the number of entries still remaining.
This avoids allocation proportional to map size for early rejection and
prevents an empty trailing window; later failures still receive deterministic
canonical diagnostics.

The public `AdmittedConversion::decode_json()` helper checks the exact bytes
passed by the custom target against `max_text_bytes`, including whitespace,
before decoding. It neither normalizes nor re-admits the source. A rejection
retains the already charged item and source bytes and adds no structured or
output charges. Built-in text-to-JSON conversion continues to check normalized
source text before decoding.

The framework structurally admits materialized values for exactly three
descriptor combinations: `Json` to `Json`, `StringMap` to `StringMap`, and
`StringMap` to `Json`. Same-descriptor delegation of an admitted `Json` value
therefore does not charge its original structure a second time. Custom-target
`decode_json()` accounts decoded nodes and payload during decoding, while
`account_json_value()` accounts the supplied materialized tree as part of that
call. Successful operations retain their cumulative charges across a later
target error; explicit tree accounting itself commits transactionally only on
success. `encode_json()` commits encoded structure and actual output bytes when
serialization succeeds. Item admission, source text bytes, structured nodes,
structured payload, and encoded output bytes are distinct budgets.

Built-in String-to-`serde_json::Value` decoding uses the dedicated last-wins
object path: keys are retained as written, including protocol-looking keys,
and duplicate keys keep the final value. This does not change
`AdmittedConversion::decode_json::<T>`, which remains typed Serde
deserialization, or the `StringMap` visitor, which rejects duplicates before
materialization. JSON number tokens outside the strict `serde_json::Number`
domain produce the value-free `NumberOutOfRange` diagnostic while preserving
the enclosing conversion error kind and source location. The domain accepts
negative integer tokens in the `i64` range, nonnegative integer tokens in the
`u64` range, and fractional or exponent tokens only when finite as `f64`.
With `serde_json/arbitrary_precision`, an already materialized `Value` such as
`1e400` can preserve identity; text decoding still rejects it and JSON encoding
also rejects it. Once the built-in path returns a bare
`Value`, caller-side recursive operations such as clone or drop are outside
the conversion session's accounting and stack guarantees.

On decode failure, the current decode's staged structure and payload roll back,
while its already charged top-level item and source bytes remain. Once decode
succeeds, those structure and payload charges stay committed even if the
custom target later returns an error.

Built-in String-to-`Value` conversion checks normalized text bytes, admits the value under the root-counted structural budget, and then uses its dedicated last-wins materializer with a 127-open-container limit. Structural depth counts the root scalar or container as one. Thus 127 nested containers followed by a terminal scalar succeed at depth 128; an empty terminal container at that same structural depth reaches the text decoder's `Deserialize` boundary because it opens a 128th container. Depth 129 with a terminal scalar is first rejected by the default structural limit 128; raising that limit reveals the text decoder's boundary. Generic `AdmittedConversion::decode_json::<T>` and already materialized `Value` paths do not use this built-in container limit. The following marked example asserts these boundaries:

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

The built-in String-to-`serde_json::Value` text path uses a dedicated
last-wins materializer. It preserves literal keys, including strings that look
like backend protocol fields, and retains the final value for duplicate keys.
This behavior does not define generic `AdmittedConversion::decode_json::<T>`,
which remains typed Serde deserialization using `T`'s implementation.
String-to-`StringMap` uses a separate `StringMapVisitor` that checks each key
while reading and rejects duplicates before materialization erases duplicate
key information. `Value` accepts arrays and objects with non-string values;
`StringMap` requires an object with unique keys and string values. Shape and
duplicate failures remain `InvalidValue` with a `Deserialize` JSON diagnostic.

JSON decode failures retain only a datatype-owned category and optional line
and column through `DataConversionError::json_diagnostic()`. This metadata
never includes input values, keys, or backend error text. Coordinates refer to
the decoder input (which may be normalized); `InvalidJson` and
`NumberOutOfRange` columns count Unicode characters, while `Deserialize`
columns count UTF-8 bytes. Missing coordinates remain `None`. `Serialization`
errors and budget failures (`LimitExceeded`) do not carry a JSON diagnostic;
the diagnostic does not alter legacy error equality or the error source chain.

The raw `ScalarItems` iterator can continue after a rejected empty item and
reports it at its original source index; it errors once when the retained-item
limit is exceeded, then exhausts. `AdmittedScalarSource` instead exhausts on
splitting or item-admission errors, including rejected empty items. A later
target-conversion failure for an already admitted item is a separate step.

## Invariants

1. A top-level converter call charges its item and input before the target runs.
2. Delegation performs no second top-level admission.
3. Every context budget error carries the active source and target types.
4. Failed String rendering and failed output admission do not commit output
   bytes.
5. A scalar-item token can be consumed only once and receives a bound context.
6. Every scalar-item token is derived from a byte-admitted source, and no item
   can outlive its exclusive session borrow.
7. Delegation is allowed only when the delegated target has the same `DataType`
   as the outer target bound to the context. A mismatch returns `Unsupported`
   before the delegated target runs; the error keeps the original source and
   outer target types. Existing item and successfully charged input usage is not
   rolled back, and the rejected delegation adds no charges or output.
8. Built-in target implementations enforce the same descriptor check at their
   direct trait entry, before consuming the admitted conversion or performing
   any conversion work. This protects direct trait calls as well as ordinary
   delegation. Custom downstream implementations still own their behavior;
   the framework does not isolate arbitrary downstream code.

## Historical API decision and current contract

The move from `&mut ConversionSession` to `AdmittedConversion` was an
intentional API decision made before the current release line. Comparing the published v0.15.5 source with this candidate confirms that
both already use `fn convert(input: AdmittedConversion<'_, '_, '_>) ->
Result<Self, DataConversionError>` and
`AdmittedConversion::convert<T>(self) -> Result<T, DataConversionError>` with
the same-descriptor guard. This historical change is not a new 0.15-to-0.16
migration requirement.

The current contract is that targets receive the admitted source and bound
policy, limits, session, and error context; same-descriptor delegation does
not repeat top-level admission or the original structure charge. A descriptor
mismatch returns `Unsupported` before the delegated target runs. If a newtype
only adds a domain constraint, use the wrapped type's descriptor and check the
constraint after delegation. For genuinely different semantics, inspect and
map `source()` and use existing budget helpers for output; do not create a
new session to bypass cumulative limits.

The 0.15-to-0.16 migration note is separate: 0.16 replaces `chrono` temporal
types with `time` types and changes their textual output as described in
[Temporal text contract and migration](#temporal-text-contract-and-migration).
That version transition does not introduce the `AdmittedConversion` decision.

## Runtime descriptors and capability discovery

For approximate comparison, positive-scale `BigDecimal` projection uses
correctly rounded decimal parsing after conservative overflow and tiny-value
preflight. This preserves coefficient digits at rounding boundaries; very
small values may project to signed zero and overflow falls back to exact
comparison. Negative-scale decimals retain the bounded integer projection.
This is an approximate-comparison rule, not a change to strict conversion.

`DataType` owns its stable name and feature-independent semantic category.
Callers use `DataType::as_str` and `DataType::category` directly.

`HashMap<String, String>` always maps to the `StringMap` descriptor through
`DataTypeOf`, including with default features. Conversion path topology has
one internal canonical matrix. The public `ConversionCapabilities` facade
first filters source and target availability using the active Cargo features,
then consults that matrix. With `converter`, same-descriptor identity paths are
available; `converter,json` adds String ↔ StringMap, StringMap → JSON, and
StringMap JSON-text encoding with entry-count preflight. It describes built-in
targets only; custom `DataConversionTarget` implementations may support other
pairs. Session admission, including the item budget, precedes dispatch, while a
built-in adapters skip the matrix check for an `Unset` source and return
`Missing` after session admission. Other unsupported built-in pairs return
`Unsupported`. This keeps feature discovery public while preventing
documentation, capability queries, and converter dispatch relationships from
developing parallel policy tables.

## Temporal text contract and migration

| Target | Text form |
| --- | --- |
| `Date` | `YYYY-MM-DD` |
| `Time` | `HH:MM:SS[.fraction]` |
| `PrimitiveDateTime` | `YYYY-MM-DDTHH:MM:SS[.fraction]`, uppercase `T`, no offset |
| Instant (`UtcDateTime`) | `T`, `t`, or one ASCII space separator, with explicit `Z/z` or `±HH:MM` offset |

The same space-delimited `2024-06-15 12:30:45` form is accepted by the Instant parser only when an explicit offset is appended (for example `2024-06-15 12:30:45Z`); `PrimitiveDateTime` requires uppercase `T` and rejects the space. Canonical string output for the date-bearing types requires years `0000..=9999`; identity conversion of already constructed values preserves the value and is not constrained by text formatting limits.

With `converter,time`, Instant text accepts `T`, `t`, or one ASCII space as
the date-time separator, an explicit `Z/z` or `±HH:MM` offset, and one through
nine fractional digits. The parser checks the fixed ASCII field layout before
delegating calendar and offset validation to `time`. Malformed delimiters,
excess digits (including trailing zeroes), and leap seconds map to
`InvalidSyntax`. UTC normalization failure or a normalized year outside
`0..=9999` maps to `OutOfRange`, independent of `time/large-dates`. The
existing source normalization and session admission occur before this parser;
rejection retains previously admitted item/input usage and adds no output.

Version 0.16 uses `time::{Date, Time, PrimitiveDateTime, UtcDateTime}` in place
of the former `chrono` temporal types. The `time` feature supplies mappings;
`converter,time` supplies conversion. Formatting trims insignificant
fractional zeroes and keeps `+00:00` for Instant. Callers migrating from 0.15
should review output snapshots and cache keys. Identity conversion of an
already typed instant and the existing `UtcDateTime` output form remain intact.
