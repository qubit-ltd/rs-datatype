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

For deterministic seed replay without loading any existing corpus, create an
empty temporary corpus for one target, copy only the selected seed files from the
table above, then run the target with one fixed seed:

```sh
tmp=$(mktemp -d)
mkdir -p "$tmp/TARGET"
cp fuzz/corpus/TARGET/<selected-seed> "$tmp/TARGET/"
CARGO_TARGET_DIR=/data/cargo/target/paseo/e97f153f-c0c3-4ad2-b01b-76fbeec34e89/worker-b-4f5fad486c25d950ad4af43e4 \
  cargo +nightly fuzz run --fuzz-dir fuzz TARGET "$tmp/TARGET" -- \
  -runs=1 -seed=1 -max_len=16384
```

Repeat for every seed (or copy all selected seeds for a target to replay them
together). The `+nightly` override is required for sanitizer instrumentation.
The normal CI smoke runner uses the standard `fuzz/corpus/<target>` locations;
the temporary corpus procedure is for reproducible, seed-only replay.
