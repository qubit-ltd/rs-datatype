#!/usr/bin/env python3
"""Compile and run the explicitly marked Rust examples in project Markdown."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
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
    metadata = subprocess.run(
        [
            "cargo", "metadata", "--locked", "--format-version", "1",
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
    root_package_id = json.loads(metadata.stdout)["resolve"]["root"]
    with tempfile.TemporaryDirectory(prefix="markdown-rust-examples-") as temporary:
        temp = Path(temporary)
        build_log = temp / "cargo-build.jsonl"
        command = [
            "cargo", "build", "--locked", "--lib", "--no-default-features",
            "--features", "converter,json", "--message-format=json",
        ]
        built = subprocess.run(command, cwd=project_root, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        build_log.write_text(built.stdout, encoding="utf-8")
        if built.returncode:
            sys.stderr.write(built.stderr)
            sys.stderr.write(built.stdout)
            return built.returncode

        artifact: Path | None = None
        package_id: str | None = None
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
            for filename in record.get("filenames", []):
                candidate = Path(filename)
                if candidate.suffix == ".rlib" and candidate.is_file():
                    artifact, package_id = candidate.resolve(), record.get("package_id")
                    break
        if artifact is None:
            print("error: cargo JSON output did not contain a qubit_datatype library rlib", file=sys.stderr)
            return 1

        for index, (relative, start, source) in enumerate(examples):
            wrapped = source if "fn main" in source else f"fn main() {{\n{source}\n}}\n"
            source_file = temp / f"example-{index}.rs"
            binary = temp / f"example-{index}"
            source_file.write_text(wrapped, encoding="utf-8")
            compile_command = [
                "rustc", "--edition=2024", str(source_file), "--extern",
                f"qubit_datatype={artifact}", "-L", f"dependency={target / 'debug' / 'deps'}",
                "-o", str(binary),
            ]
            compiled = subprocess.run(compile_command, cwd=project_root, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            if compiled.returncode:
                print(f"FAIL {relative}:{start}: rustc failed (candidate package {package_id})", file=sys.stderr)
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
