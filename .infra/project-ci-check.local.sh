#!/usr/bin/env bash
set -euo pipefail

project_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
metadata_file=$(mktemp)
trap 'rm -f "$metadata_file"' EXIT

cargo metadata --locked --format-version 1 --manifest-path "$project_root/fuzz/Cargo.toml" >"$metadata_file"

python3 - "$metadata_file" "$project_root/Cargo.toml" <<'PY'
import json
import pathlib
import sys

metadata_path = pathlib.Path(sys.argv[1])
expected_manifest = pathlib.Path(sys.argv[2]).resolve()
metadata = json.loads(metadata_path.read_text())
root_id = metadata.get("resolve", {}).get("root")
if not root_id:
    raise SystemExit("error: fuzz metadata has no workspace root package")

nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
packages = {package["id"]: package for package in metadata["packages"]}
root_node = nodes.get(root_id)
if root_node is None:
    raise SystemExit("error: fuzz metadata workspace root is missing from resolve graph")

datatype_dependencies = [
    dependency
    for dependency in root_node["deps"]
    if dependency["name"].replace("_", "-") == "qubit-datatype"
]
if len(datatype_dependencies) != 1:
    raise SystemExit(
        "error: fuzz workspace root must resolve exactly one qubit-datatype dependency"
    )

package = packages.get(datatype_dependencies[0]["pkg"])
if package is None:
    raise SystemExit("error: resolved qubit-datatype package is missing from metadata")
manifest = pathlib.Path(package["manifest_path"]).resolve()
if package["name"] != "qubit-datatype" or package["source"] is not None:
    raise SystemExit("error: fuzz qubit-datatype dependency is not a local package")
if manifest != expected_manifest:
    raise SystemExit(
        "error: fuzz qubit-datatype dependency resolves to "
        f"{manifest}, expected {expected_manifest}"
    )

print(f"fuzz lock preflight passed: qubit-datatype at {manifest}")
PY

python3 "$project_root/.infra/check-markdown-rust-examples.py" --root "$project_root"
