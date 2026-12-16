# Qubit Datatype

[![Rust CI](https://github.com/qubit-ltd/rs-datatype/actions/workflows/ci.yml/badge.svg)](https://github.com/qubit-ltd/rs-datatype/actions/workflows/ci.yml)
[![Coverage](https://img.shields.io/endpoint?url=https://qubit-ltd.github.io/rs-datatype/coverage-badge.json)](https://qubit-ltd.github.io/rs-datatype/coverage/)
[![Crates.io](https://img.shields.io/crates/v/qubit-datatype.svg?color=blue)](https://crates.io/crates/qubit-datatype)
[![Rust](https://img.shields.io/badge/rust-1.100.1+-blue.svg?logo=rust)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![中文文档](https://img.shields.io/badge/文档-中文版-blue.svg)](README.zh_CN.md)

`qubit-datatype` helps Rust services turn configuration, protocol, and ingestion
values into typed values when their source type is known only at run time. It
provides stable type descriptors, exact mixed-numeric comparison, and
policy-driven conversion so precision loss, accepted text, and resource use
remain explicit. API-level details are available on [docs.rs](https://docs.rs/qubit-datatype).

## Installation

The default build has no optional dependencies and provides `DataType`,
`DataTypeOf`, `NumberRef`, and numeric comparison:

```toml
[dependencies]
qubit-datatype = "0.17.0"
```

Enable `converter` for runtime conversion, then add only the rich type families
your service needs:

```toml
[dependencies]
qubit-datatype = { version = "0.17.0", default-features = false, features = ["converter"] }
```

These registry examples apply after the corresponding version has been
released.

| Feature | Adds |
| --- | --- |
| `duration` | Duration units, checked arithmetic, text codecs, formatting, and Serde adapters |
| `converter` | Runtime scalar, string, Duration, map, and batch conversion; includes `duration` |
| `time`, `big-integer`, `big-decimal`, `url` | Corresponding type mappings; combine with `converter` for conversion |
| `json` | `serde_json::Value` mapping; combine with `converter` for JSON text and StringMap conversion paths |
| `big-number` | Compatibility alias for `big-integer` and `big-decimal` |
| `all` | `converter` and every rich-type feature |

Rich-type features do not enable `converter` themselves.

`HashMap<String, String>` always has the `StringMap` descriptor through
`DataTypeOf`, even with default features. The descriptor mapping is independent
of `converter`; with `converter`, same-descriptor identity conversion is
available. Combining `converter,json` enables String ↔ `StringMap`,
`StringMap` → `serde_json::Value`, and JSON text → `serde_json::Value`; it also
lets `StringMap` encode as JSON text. The StringMap-to-String encoder preflights
`max_map_entries_limit()` before
collecting or sorting entries, with `MapEntries` taking precedence over later
serialization limits. JSON text materialized as `Value` preserves literal keys and
keeps the last duplicate value; `StringMap` requires unique keys and string
values. Generic `AdmittedConversion::decode_json::<T>` continues to use `T`'s
Serde implementation. The built-in capability matrix and actual target entry
points use the same feature-gated paths.

## Quick start: typed deployment settings

For a service that receives `PORT=8080`, `ADMIN_ENABLED=yes`, and
`RETRY_DELAY=1500ms`, select the environment-oriented policy explicitly and
convert each value to its requested Rust type:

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

The result is observable: each value has its requested type, and no trimming,
Boolean alias, rounding, or Duration interpretation was selected implicitly.

## Why this crate exists

Runtime values cross trust and representation boundaries. Ad hoc parsing can
quietly round a number, accept an unintended spelling, or let a large value
consume unbounded work. This crate keeps three concerns separate:

- `DataType` and `DataTypeOf` provide a stable vocabulary for schemas and metadata.
- `NumberRef` compares unlike numeric representations without routing integers
  through `f64`; handle NaN before sorting or creating ordered keys because it is unordered. Use `Exact` for validation, storage, deterministic ordering, and keys.
- `DataConverter`, `ConversionPolicy`, and `ConversionLimits` make conversion
  semantics and resource bounds explicit. Use `ConversionSession` only when
  several calls must share a cumulative operation budget.

## What it provides—and does not provide

The capability matrix describes built-in targets only. A conversion session admits each item before dispatch. Built-in adapters skip the matrix check for an `Unset` source and return `Missing`; other unsupported built-in pairs return `DataConversionErrorKind::Unsupported`. Custom `DataConversionTarget` implementations may accept additional pairs. It is not a general-purpose
serialization framework and does not make arbitrary pairs convertible.

Strict conversion is the default: it preserves whitespace and rejects
fractional-to-integer truncation, numeric-to-float rounding, text-to-float
rounding, and inexact Duration output. `ConversionPolicy::lossy()` and
`ConversionPolicy::env_friendly()` are deliberate alternatives. Errors retain
stable kind and type context, but not source values, so the crate does not
expose secrets such as environment-variable contents.

Numeric text syntax is target-specific: `BigDecimal` preserves underscore
forms accepted by its parser, while integer targets reject them. See the
[numeric text section of the user guide](doc/user_guide.md#profiles-and-numeric-text-syntax).

Text converted to `time::UtcDateTime` requires both `converter` and `time`. `Date` uses `YYYY-MM-DD`, `Time` uses `HH:MM:SS[.fraction]`, and `PrimitiveDateTime` requires uppercase `T` with no offset. Instant uses RFC 3339 with explicit `Z/z` or `±HH:MM`; its date/time separator accepts `T`, `t`, or one ASCII space. Fractions contain one to nine
digits. Extra digits (including trailing zeros), malformed delimiters, and
leap seconds are rejected under every policy. UTC normalization outside years
`0000` through `9999` returns `OutOfRange`, even with `time/large-dates`.

Version 0.16 uses `time::{Date, Time, PrimitiveDateTime, UtcDateTime}` in place
of the former `chrono` temporal types. Its textual output trims insignificant
fractional zeroes and formats instants with `+00:00`; update snapshots and
cache keys when migrating from 0.15.

`DataType`'s lowercase spellings, returned by `as_str`, accepted by Serde, and
listed in `DataType::ALL`, are a compatibility surface. Platform-sized `isize`
and `usize` are intentionally omitted because their representation is target-dependent.

## Learn more

Read the [English user guide](doc/user_guide.md) or the
[中文用户手册](doc/user_guide.zh_CN.md) for the full configuration scenario,
sessions, diagnostics, Duration text, and troubleshooting. See the
[design note](doc/design.md), [中文设计说明](doc/design.zh_CN.md), and
[API documentation](https://docs.rs/qubit-datatype) for further detail.
For a runnable scalar-string-to-list example covering skipped entries,
original error indices, and a shared item budget, see
[Read a deployment port list](doc/user_guide.md#read-a-deployment-port-list).
Before running Cargo, prepare the sibling `../rs-json` development dependency
on `dev-starfish` with `./.infra/bin/prepare-local-path-dependencies.sh`, then
run `cargo run --example deployment_lists --features converter`.

## Testing

Before running Cargo commands, prepare the local path dependency. This checks
out the sibling `../rs-json` repository on its `dev-starfish` development
branch:

```bash
./.infra/bin/prepare-local-path-dependencies.sh
```

```bash
# Run tests with the default feature set
cargo test

# Run tests with all declared features
cargo test --all-features

# Project CI checks
./.infra/bin/ci-check.sh

# Check code coverage
./.infra/bin/coverage.sh
```

The commands above cover ordinary development and CI. Package verification is
for release preparation and is not part of the ordinary CI check.

## License

Copyright (c) 2025 - 2026. Haixing Hu. All rights reserved.

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE) for the
full license text.

## Contributing

Contributions are welcome. Please follow the Rust API guidelines, keep public
API documentation and tests current, and run `./.infra/bin/align-ci.sh` to format code and
`./.infra/bin/ci-check.sh` to satisfy CI requirements before submitting a pull request.

## Author

**Haixing Hu** - *Qubit Co. Ltd.*

Repository: [https://github.com/qubit-ltd/rs-datatype](https://github.com/qubit-ltd/rs-datatype)
