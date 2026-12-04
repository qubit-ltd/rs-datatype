# Conversion execution boundary

## Problem

`ConversionSession` owns cumulative policy and resource accounting. Passing it
to every `DataConversionTarget` also gave downstream targets raw operations
that could charge an arbitrary type pair, repeat an admission, or omit one.
Those mistakes are easy to compile and difficult to audit from a caller.

## Decision

The public target-extension boundary is `AdmittedConversion<'_, '_, '_>`.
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
replays entries canonically using a fixed eight-entry lexicographic prefix,
then sorts only the remaining suffix. A rejection within the fixed prefix
does not allocate in proportion to map size; when the prefix passes, sorting
the suffix provides deterministic diagnostics for later failures.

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
the enclosing conversion error kind and source location. The same numeric
domain applies when encoding JSON. Once the built-in path returns a bare
`Value`, caller-side recursive operations such as clone or drop are outside
the conversion session's accounting and stack guarantees.

On decode failure, the current decode's staged structure and payload roll back,
while its already charged top-level item and source bytes remain. Once decode
succeeds, those structure and payload charges stay committed even if the
custom target later returns an error.

Structured depth admission is separate from the text target deserializer's
nesting limit. With the locked `serde_json` dependency, tested nested-array
and nested-object target shapes succeed as text at root-counted depth 128 and
report a deserialization error at 129 if structural admission permits them.
The default `max_depth` is 128, so depth 129 normally reports
`StructuredDepth` before deserialization. To observe the text deserializer's
boundary, raise the structural limit, for example:

<!-- rust-example-test: structured-depth -->
```rust
use qubit_datatype::{ConversionLimits, StructuredConversionLimits};

let limits = ConversionLimits::builder()
    .structured_limits(StructuredConversionLimits::builder().max_depth(150).build())
    .build();
assert_eq!(limits.structured().max_depth(), 150);
```

With that setting, depth 129 materialized values pass structural admission,
while text decoding of the tested shapes reports a deserialization error.
Depth 151 remains structurally rejected. These numeric text boundaries are
observations for the locked dependency and tested shapes, not universal
`serde_json` guarantees.
Custom targets calling `AdmittedConversion::decode_json()` use the same text
deserializer boundary.

The built-in `serde_json::Value` path in `structured.rs` delegates text
materialization to `serde_json`, so duplicate object keys follow backend
materialization behavior and the last value is retained. `StringMap` instead
uses `StringMapVisitor` to check each key while reading and reject duplicates;
this is only possible before materialization erases duplicate-key information.
`Value` accepts arrays and objects with non-string values. `StringMap` requires
an object with unique keys and string values. These shape and duplicate failures
remain `InvalidValue` with a `Deserialize` JSON diagnostic.

JSON decode failures retain only a datatype-owned category and optional line
and column through `DataConversionError::json_diagnostic()`. This metadata
never includes input values, keys, or backend error text. Coordinates refer to
the decoder input (which may be normalized); syntax columns count Unicode
characters, while target-deserialization columns count UTF-8 bytes. Missing
coordinates remain `None`. Budget failures retain their existing
`LimitExceeded` classification and do not carry a JSON diagnostic; the
diagnostic does not alter legacy error equality or the error source chain.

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
intentional API decision made before the current release line. The published
v0.15.5 `DataConversionTarget::convert` signature already accepts
`AdmittedConversion<'_, '_, '_>`, and `AdmittedConversion::convert` already
enforces the same-descriptor guard. This historical change is not a new
0.15-to-0.16 migration requirement.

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

Conversion path topology has one internal canonical matrix. The public
`ConversionCapabilities` facade first filters source and target availability
using the active Cargo features, then consults that matrix. It describes built-in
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
