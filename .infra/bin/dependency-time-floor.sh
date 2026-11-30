#!/usr/bin/env bash
set -euo pipefail

project_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
mode=${1:---check}

if [[ $# -gt 1 || ( "$mode" != --check && "$mode" != --enforce ) ]]; then
    echo "usage: ./.infra/bin/dependency-time-floor.sh [--check|--enforce]" >&2
    exit 2
fi

python3 - "$project_root" "$mode" <<'PY'
from pathlib import Path
import re
import sys

root = Path(sys.argv[1])
mode = sys.argv[2]
floor = "^0.3.55"
targets = (
    (root / "Cargo.toml", {"[dependencies]", "[dev-dependencies]"}, 2, "root"),
    (root / "fuzz/Cargo.toml", {"[dependencies]"}, 1, "fuzz"),
)
time_line = re.compile(r'^(\s*time\s*=\s*\{\s*version\s*=\s*")(.*?)(".*)$')

for manifest, sections, expected_count, label in targets:
    lines = manifest.read_text(encoding="utf-8").splitlines(keepends=True)
    section = ""
    count = 0
    changed = False
    output = []
    for line in lines:
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            section = stripped
        if section in sections and re.match(r"^\s*time\s*=", line):
            match = time_line.match(line.rstrip("\r\n"))
            if match is None:
                raise SystemExit(f"error: cannot parse time dependency in {manifest}")
            count += 1
            if match.group(2) != floor:
                if mode == "--check":
                    raise SystemExit(f"error: {label} time dependency must stay at {floor}")
                ending = "\r\n" if line.endswith("\r\n") else "\n" if line.endswith("\n") else ""
                line = f"{match.group(1)}{floor}{match.group(3)}{ending}"
                changed = True
        output.append(line)
    if count != expected_count:
        raise SystemExit(f"error: expected {expected_count} time dependency declarations in {label}, found {count}")
    if changed:
        manifest.write_text("".join(output), encoding="utf-8", newline="")

if mode == "--check":
    print("time dependency floors match ^0.3.55")
else:
    print("time dependency floors enforced at ^0.3.55")
PY
