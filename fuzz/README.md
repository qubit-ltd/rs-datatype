# Fuzz seed corpus

These small, named seeds are committed under `corpus/<target>/`, the default
corpus path used by `cargo fuzz run <target>` and the configured rs-infra
fuzz smoke runner. The runner settings remain `smoke`, 10 seconds per target,
and a 16,384-byte maximum input.

| Target | Seed | Purpose |
| --- | --- | --- |
| `conversion_text` | `valid-instant-rfc3339.txt` | Valid nanosecond RFC 3339 instant. |
| `conversion_text` | `invalid-instant-second-60.txt` | Invalid second 60; explicit invalid-Instant regression case. |
| `conversion_text` | `valid-float-scientific.txt` | Valid signed scientific float text. |
| `conversion_text` | `invalid-float-double-point.txt` | Invalid float syntax. |
| `scalar_collection` | `keep-empty-items-with-multibyte-utf8.bin` | Keep policy, comma delimiter, empty item, and valid `é` UTF-8. |
| `numeric_comparison` | `42-byte-header-and-one-byte-coefficient.bin` | 42-byte fixed header plus coefficient byte; enters comparison checks. |
| `conversion_budget` | `exact-eight-byte-text-budget.bin` | First byte sets an eight-byte limit matching the unchanged UTF-8 text output. |
| `conversion_budget` | `one-byte-budget-rejects-long-text.bin` | First byte sets a one-byte limit for longer text output. |

To replay the RFC 3339 regression seed directly, copy that one file to an
external temporary directory and pass the file itself as the input corpus:

```sh
project_root=$(pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/rs-datatype-fuzz-replay.XXXXXX")
mkdir -p "$tmp/artifacts"
cp "$project_root/fuzz/corpus/conversion_text/valid-instant-rfc3339.txt" \
  "$tmp/valid-instant-rfc3339.txt"
cargo +nightly-2026-06-05 fuzz run --fuzz-dir "$project_root/fuzz" \
  conversion_text "$tmp/valid-instant-rfc3339.txt" -- \
  -runs=1 -max_len=16384 -artifact_prefix="$tmp/artifacts/"
```

Run the command from the project root after the `fuzz-lock-preflight` check
passes. The `project_root` path anchors the command's project inputs to the
current checkout. It inherits the caller's `CARGO_TARGET_DIR`; the copied input
and any reproducer artifacts stay outside the project. The normal CI smoke
runner continues to use the standard `fuzz/corpus/<target>` locations.
