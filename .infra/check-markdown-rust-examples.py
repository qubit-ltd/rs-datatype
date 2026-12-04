#!/usr/bin/env python3
"""Compile and run the explicitly marked Rust examples in project Markdown."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile

MARKER = "<!-- rust-example-test -->"
DOCUMENTS = (
    "doc/user_guide.md",
    "doc/user_guide.zh_CN.md",
    "doc/design.md",
    "doc/design.zh_CN.md",
)


class CheckError(Exception):
    pass


def extract(path: Path, relative: str) -> tuple[int, str]:
    lines = path.read_text(encoding="utf-8").splitlines()
    markers = [index for index, line in enumerate(lines) if line.strip() == MARKER]
    if len(markers) != 1:
        if len(markers) > 1:
            line = markers[1] + 2
        else:
            line = next(
                (index + 1 for index, content in enumerate(lines) if content.strip() == "```rust"),
                1,
            )
        raise CheckError(f"{relative}:{line}: expected exactly one {MARKER} marker")

    marker_index = markers[0]
    start = marker_index + 2
    if marker_index + 1 >= len(lines):
        raise CheckError(f"{relative}:{start}: marker is not followed by a Rust fence")
    fence = lines[marker_index + 1].strip()
    if fence != "```rust":
        raise CheckError(f"{relative}:{start}: marker must be followed by an independent Rust fence")

    closing = next(
        (index for index in range(marker_index + 2, len(lines)) if lines[index].strip() == "```"),
        None,
    )
    if closing is None:
        raise CheckError(f"{relative}:{start}: Rust fence is not closed")
    return start, "\n".join(lines[marker_index + 2 : closing]) + "\n"


def parser_self_test() -> None:
    cases = {
        "missing": ("text\n", "expected exactly one"),
        "duplicate": (f"{MARKER}\n```rust\nx\n```\n{MARKER}\n```rust\ny\n```\n", "expected exactly one"),
        "wrong_type": (f"{MARKER}\n```text\nx\n```\n", "followed by an independent Rust fence"),
        "unclosed": (f"{MARKER}\n```rust\nx\n", "not closed"),
    }
    with tempfile.TemporaryDirectory(prefix="markdown-rust-parser-") as directory:
        path = Path(directory) / "sample.md"
        for name, (content, expected) in cases.items():
            path.write_text(content, encoding="utf-8")
            try:
                extract(path, "sample.md")
            except CheckError as error:
                if expected not in str(error) or "sample.md:" not in str(error):
                    raise CheckError(f"parser case {name} reported an unexpected error: {error}") from error
            else:
                raise CheckError(f"parser case {name} unexpectedly passed")
            print(f"PASS parser negative case: {name}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    parser.add_argument("--parser-self-test", action="store_true")
    arguments = parser.parse_args()
    if arguments.parser_self_test:
        parser_self_test()
        return 0

    root = arguments.root.resolve()
    project_root = Path(__file__).resolve().parent.parent
    examples: list[tuple[str, int, str]] = []
    try:
        for relative in DOCUMENTS:
            start, source = extract(root / relative, relative)
            examples.append((relative, start, source))
    except (OSError, CheckError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1

    target = Path(os.environ.get("CARGO_TARGET_DIR", project_root / "target")).resolve()
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target)
    rustc = shlex.split(env.get("RUSTC", "rustc"))
    rustc_info = subprocess.run(
        [*rustc, "-vV"], text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    if rustc_info.returncode:
        sys.stderr.write(rustc_info.stderr)
        return rustc_info.returncode
    host = next(
        (line.removeprefix("host: ") for line in rustc_info.stdout.splitlines() if line.startswith("host: ")),
        None,
    )
    if host is None:
        print("error: selected rustc did not report a host triple", file=sys.stderr)
        return 1
    requested_target = env.get("CARGO_BUILD_TARGET")
    if requested_target and requested_target != host:
        print(
            f"SKIP native Markdown execution: configured target {requested_target} "
            f"differs from rustc host {host}",
            file=sys.stderr,
        )
        return 0
    metadata = subprocess.run(
        [
            "cargo", "metadata", "--locked", "--format-version", "1",
            "--no-default-features", "--features", "converter,json",
            "--manifest-path", str(project_root / "Cargo.toml"),
        ],
        cwd=project_root,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if metadata.returncode:
        sys.stderr.write(metadata.stderr)
        return metadata.returncode
    metadata_json = json.loads(metadata.stdout)
    root_package_id = metadata_json["resolve"]["root"]
    package = next(
        (package for package in metadata_json["packages"] if package["id"] == root_package_id),
        None,
    )
    if package is None or package["name"] != "qubit-datatype":
        print("error: Cargo metadata root is not qubit-datatype", file=sys.stderr)
        return 1
    library_targets = [
        target_info for target_info in package["targets"]
        if target_info["name"] == "qubit_datatype" and "lib" in target_info["kind"]
    ]
    if len(library_targets) != 1:
        print("error: Cargo metadata did not identify one qubit_datatype library target", file=sys.stderr)
        return 1
    root_node = next(
        (node for node in metadata_json["resolve"]["nodes"] if node["id"] == root_package_id),
        None,
    )
    enabled_features = set(root_node["features"]) if root_node else set()
    requested_features = {"converter", "json"}
    expected_features = {"converter", "duration", "json"}
    if enabled_features != expected_features:
        print(
            "error: Cargo metadata feature set mismatch: "
            f"expected {sorted(expected_features)}, got {sorted(enabled_features)}",
            file=sys.stderr,
        )
        return 1
    target_directory = Path(metadata_json["target_directory"]).resolve()
    print(
        f"markdown artifact context: package={package['name']} triple={host} "
        f"features={','.join(sorted(requested_features))} "
        f"(resolved={','.join(sorted(enabled_features))})"
    )
    with tempfile.TemporaryDirectory(prefix="markdown-rust-examples-") as temporary:
        temp = Path(temporary)
        build_log = temp / "cargo-build.jsonl"
        command = [
            "cargo", "build", "--locked", "--lib", "--no-default-features",
            "--features", "converter,json", "--target", host, "--message-format=json",
        ]
        built = subprocess.run(command, cwd=project_root, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        build_log.write_text(built.stdout, encoding="utf-8")
        if built.returncode:
            sys.stderr.write(built.stderr)
            sys.stderr.write(built.stdout)
            return built.returncode

        artifacts: list[Path] = []
        for line in build_log.read_text(encoding="utf-8").splitlines():
            try:
                record = json.loads(line)
            except json.JSONDecodeError:
                continue
            if record.get("reason") != "compiler-artifact":
                continue
            if record.get("package_id") != root_package_id:
                continue
            if record.get("target", {}).get("name") != "qubit_datatype":
                continue
            if "lib" not in record.get("target", {}).get("kind", []):
                continue
            record_features = set(record.get("features", []))
            if record_features != expected_features:
                continue
            for filename in record.get("filenames", []):
                candidate = Path(filename)
                if (
                    candidate.suffix == ".rmeta"
                    and re.fullmatch(r"libqubit_datatype-[0-9a-f]{16}\.rmeta", candidate.name)
                ):
                    sidecar = candidate.with_suffix(".rlib")
                    if sidecar.is_file():
                        artifacts.append(sidecar.resolve())
        artifacts = sorted(set(artifacts))
        if len(artifacts) != 1:
            print(
                "error: Cargo JSON output did not identify exactly one hashed "
                f"qubit_datatype rlib with features {sorted(expected_features)}",
                file=sys.stderr,
            )
            return 1
        artifact = artifacts[0]
        expected_target_dir = target_directory / host / "debug" / "deps"
        host_deps = target_directory / "debug" / "deps"
        artifact_deps = artifact.parent
        if artifact_deps != expected_target_dir:
            print(
                "error: selected rlib is outside the metadata target/host deps directory: "
                f"{artifact}",
                file=sys.stderr,
            )
            return 1
        print(
            f"selected markdown rlib: package={package['name']} triple={host} "
            f"features={','.join(sorted(requested_features))} artifact={artifact}"
        )

        for index, (relative, start, source) in enumerate(examples):
            wrapped = source if "fn main" in source else f"fn main() {{\n{source}\n}}\n"
            source_file = temp / f"example-{index}.rs"
            binary = temp / f"example-{index}"
            source_file.write_text(wrapped, encoding="utf-8")
            compile_command = [
                *rustc, "--edition=2024", "--target", host, str(source_file), "--extern",
                f"qubit_datatype={artifact}", "-L", f"dependency={artifact_deps}",
                "-L", f"dependency={host_deps}",
                "-o", str(binary),
            ]
            compiled = subprocess.run(compile_command, cwd=project_root, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            if compiled.returncode:
                print(
                    f"FAIL {relative}:{start}: rustc failed "
                    f"(candidate package {package['name']}, triple {host}, "
                    f"features {','.join(sorted(requested_features))}, rlib {artifact})",
                    file=sys.stderr,
                )
                sys.stderr.write(compiled.stderr)
                return compiled.returncode
            run = subprocess.run([str(binary)], cwd=project_root, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            if run.returncode:
                print(f"FAIL {relative}:{start}: example exited {run.returncode}", file=sys.stderr)
                sys.stderr.write(run.stderr)
                return run.returncode
            print(f"PASS {relative}:{start}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except CheckError as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
