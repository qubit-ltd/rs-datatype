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
try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - fail closed on older Python.
    tomllib = None

MARKER = "<!-- rust-example-test -->"
DOCUMENTS = (
    "doc/user_guide.md",
    "doc/user_guide.zh_CN.md",
    "doc/design.md",
    "doc/design.zh_CN.md",
)


class CheckError(Exception):
    pass


def _config_target_entries(
    config_path: Path, active: set[Path]
) -> list[tuple[list[str], str, bool]]:
    """Return build.target values from a Cargo config and its includes, low to high."""
    resolved = config_path.resolve()
    if resolved in active:
        raise CheckError(f"Cargo config include cycle at {resolved}")
    if tomllib is None:
        raise CheckError("Python tomllib is unavailable; cannot safely resolve Cargo build.target")
    try:
        document = tomllib.loads(resolved.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, tomllib.TOMLDecodeError) as error:
        raise CheckError(f"cannot parse Cargo config {resolved}: {error}") from error
    active.add(resolved)
    targets: list[tuple[list[str], str, bool]] = []
    includes = document.get("include", [])
    if not isinstance(includes, list):
        raise CheckError(f"Cargo config {resolved} has an invalid include value")
    for include in includes:
        optional = False
        if isinstance(include, str):
            include_path = include
        elif isinstance(include, dict) and isinstance(include.get("path"), str):
            include_path = include["path"]
            optional = include.get("optional", False)
            if not isinstance(optional, bool):
                raise CheckError(f"Cargo config {resolved} has an invalid include optional flag")
        else:
            raise CheckError(f"Cargo config {resolved} has an unsupported include entry")
        if not include_path.endswith(".toml"):
            raise CheckError(f"Cargo config {resolved} includes non-.toml path {include_path!r}; Cargo include paths must end in .toml")
        included_path = (resolved.parent / include_path).resolve()
        if not included_path.exists() and optional:
            continue
        targets.extend(_config_target_entries(included_path, active))
    build = document.get("build", {})
    if not isinstance(build, dict):
        raise CheckError(f"Cargo config {resolved} has an invalid [build] table")
    if "target" in build:
        value = build["target"]
        is_array = isinstance(value, list)
        values = [value] if isinstance(value, str) else value
        if not isinstance(values, list) or not all(isinstance(item, str) for item in values):
            raise CheckError(f"Cargo config {resolved} has an unsupported build.target value")
        targets.append((values, str(resolved), is_array))
    active.remove(resolved)
    return targets


def configured_target(project_root: Path, env: dict[str, str]) -> tuple[list[str], str]:
    """Resolve Cargo's build.target from its environment and config-file hierarchy."""
    if "CARGO_BUILD_TARGET" in env:
        value = env["CARGO_BUILD_TARGET"]
        if not value.strip():
            raise CheckError("CARGO_BUILD_TARGET is empty; cannot safely resolve Cargo target")
        return [value], "CARGO_BUILD_TARGET"
    cargo_home = Path(env.get("CARGO_HOME", Path.home() / ".cargo")).expanduser()
    if not cargo_home.is_absolute():
        cargo_home = project_root / cargo_home
    config_paths: list[Path] = []
    for directory in reversed((project_root, *project_root.parents)):
        config_dir = directory / ".cargo"
        for name in ("config", "config.toml"):
            candidate = config_dir / name
            if candidate.is_file():
                config_paths.append(candidate)
                break
    for name in ("config", "config.toml"):
        candidate = cargo_home / name
        if candidate.is_file():
            config_paths.insert(0, candidate)
            break
    merged: list[str] = []
    merged_is_array = False
    source = "Cargo default host target"
    for config_path in config_paths:
        for values, config_source, is_array in _config_target_entries(config_path, set()):
            if is_array and merged_is_array:
                merged.extend(values)
            else:
                merged = values.copy()
                merged_is_array = is_array
            source = config_source
    # Cargo's empty target list means no explicit cross target: use host.
    return merged or ["host-tuple"], source


def resolve_targets(project_root: Path, env: dict[str, str], host: str) -> tuple[bool, str]:
    targets, source = configured_target(project_root, env)
    if "host-tuple" in targets or host in targets:
        return True, source
    return False, source


def config_self_test() -> None:
    with tempfile.TemporaryDirectory(prefix="markdown-cargo-config-") as directory:
        root = Path(directory)
        home = root / "home"; home.mkdir()
        project = root / "project"; (project / ".cargo").mkdir(parents=True)
        def write(path: Path, content: str) -> None:
            path.parent.mkdir(parents=True, exist_ok=True); path.write_text(content, encoding="utf-8")
        cases = [
            ("default", "", "host-tuple", True),
            ("explicit host", '[build]\ntarget = "x86_64-unknown-linux-gnu"\n', "x86_64-unknown-linux-gnu", True),
            ("host tuple", '[build]\ntarget = "host-tuple"\n', "host-tuple", True),
            ("empty array", '[build]\ntarget = []\n', "host-tuple", True),
            ("host plus cross", '[build]\ntarget = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]\n', "x86_64-unknown-linux-gnu", True),
            ("cross only", '[build]\ntarget = ["aarch64-unknown-linux-gnu"]\n', "x86_64-unknown-linux-gnu", False),
        ]
        for name, content, host, expected in cases:
            config = project / ".cargo" / "config.toml"
            write(config, content)
            if name == "default": config.unlink()
            env = {"CARGO_HOME": str(home)}
            should_run, _ = resolve_targets(project, env, host)
            if should_run != expected: raise CheckError(f"config case {name} expected run={expected}, got {should_run}")
            print(f"PASS Cargo config case: {name}")
        config = project / ".cargo" / "config.toml"
        write(home / "config.toml", '[build]\ntarget = "aarch64-unknown-linux-gnu"\n')
        write(config, '[build]\ntarget = "x86_64-unknown-linux-gnu"\n')
        if not resolve_targets(project, {"CARGO_HOME": str(home)}, "x86_64-unknown-linux-gnu")[0]: raise CheckError("config priority case failed")
        print("PASS Cargo config case: priority")
        write(config, 'include = [{ path = "optional.toml", optional = true }]\n[build]\ntarget = "x86_64-unknown-linux-gnu"\n')
        resolve_targets(project, {"CARGO_HOME": str(home)}, "x86_64-unknown-linux-gnu")
        print("PASS Cargo config case: optional include")
        write(config, 'include = [{ path = "bad.txt", optional = true }]\n')
        try: resolve_targets(project, {"CARGO_HOME": str(home)}, "x86_64-unknown-linux-gnu")
        except CheckError as error:
            if ".toml" not in str(error): raise
        else: raise CheckError("invalid include extension unexpectedly passed")
        print("PASS Cargo config case: include extension validation")
        write(config, '[build]\ntarget = { nested = true }\n')
        try: resolve_targets(project, {"CARGO_HOME": str(home)}, "x86_64-unknown-linux-gnu")
        except CheckError as error:
            if "unsupported build.target" not in str(error): raise
        else: raise CheckError("invalid nested target unexpectedly passed")
        print("PASS Cargo config negative case: invalid nested target")
        write(config, 'include = [{ path = "missing.toml", optional = false }]\n')
        try: resolve_targets(project, {"CARGO_HOME": str(home)}, "x86_64-unknown-linux-gnu")
        except CheckError as error:
            if "cannot parse Cargo config" not in str(error): raise
        else: raise CheckError("missing required include unexpectedly passed")
        print("PASS Cargo config negative case: required include is readable")


DEPENDENCY_TABLES = {"dependencies", "dev-dependencies", "build-dependencies"}
DEPENDENCY_PATH = re.compile(r"(?P<prefix>\bpath\s*=\s*)(?P<quote>[\"'])(?P<path>.*?)(?P=quote)")
TABLE_HEADER = re.compile(r"^\s*\[([^\]]+)\]\s*(?:#.*)?$")


def _is_dependency_table(table: str) -> bool:
    parts = table.split(".")
    return any(part in DEPENDENCY_TABLES for part in parts) or (
        len(parts) >= 2 and parts[0] == "workspace" and parts[1] == "dependencies"
    )


def mirror_dependency_paths(
    manifest_text: str, manifest_directory: Path, packages: list[dict[str, object]]
) -> str:
    """Make dependency path values resolve to the candidate metadata packages."""
    package_by_directory = {
        Path(str(package["manifest_path"])).resolve().parent: package
        for package in packages
        if package.get("source") is None
    }
    lines = manifest_text.splitlines(keepends=True)
    result: list[str] = []
    in_dependency_table = False
    for line in lines:
        header = TABLE_HEADER.match(line)
        if header:
            in_dependency_table = _is_dependency_table(header.group(1))
        if not in_dependency_table:
            result.append(line)
            continue

        def replace_path(match: re.Match[str]) -> str:
            candidate_directory = (manifest_directory / match.group("path")).resolve()
            package = package_by_directory.get(candidate_directory)
            if package is None:
                raise CheckError(
                    f"relative dependency path {match.group('path')!r} does not resolve "
                    "to a local package in candidate Cargo metadata"
                )
            expected_manifest = candidate_directory / "Cargo.toml"
            if Path(str(package["manifest_path"])).resolve() != expected_manifest.resolve():
                raise CheckError(
                    f"relative dependency path {match.group('path')!r} resolves to "
                    f"unexpected package manifest {package['manifest_path']}"
                )
            return match.group("prefix") + json.dumps(str(candidate_directory))

        result.append(DEPENDENCY_PATH.sub(replace_path, line))
    return "".join(result)


def manifest_self_test() -> None:
    """Prove relative candidate dependencies survive an external package mirror."""
    with tempfile.TemporaryDirectory(prefix="markdown-cargo-path-fixture-") as directory:
        root = Path(directory)
        candidate = root / "candidate"
        local_dependency = root / "candidate-dependency"
        mirror = root / "external" / "mirror"
        for package_dir in (candidate, local_dependency, mirror):
            (package_dir / "src").mkdir(parents=True)
        (local_dependency / "Cargo.toml").write_text(
            '[package]\nname = "candidate-dependency"\nversion = "0.1.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        (local_dependency / "src/lib.rs").write_text("pub fn value() {}\n", encoding="utf-8")
        candidate_manifest = candidate / "Cargo.toml"
        candidate_manifest.write_text(
            '[package]\nname = "synthetic-candidate"\nversion = "0.1.0"\nedition = "2024"\n\n'
            '[dependencies]\ncandidate-dependency = { path = "../candidate-dependency" }\n',
            encoding="utf-8",
        )
        (candidate / "src/lib.rs").write_text("pub fn use_dependency() { candidate_dependency::value(); }\n", encoding="utf-8")
        metadata = subprocess.run(
            ["cargo", "metadata", "--offline", "--format-version", "1", "--manifest-path", str(candidate_manifest)],
            cwd=candidate, text=True, capture_output=True,
        )
        if metadata.returncode:
            raise CheckError("relative-path candidate fixture metadata failed: " + metadata.stderr.strip())
        candidate_metadata = json.loads(metadata.stdout)
        rewritten = mirror_dependency_paths(
            candidate_manifest.read_text(encoding="utf-8"), candidate, candidate_metadata["packages"]
        )
        mirror_manifest = mirror / "Cargo.toml"
        mirror_manifest.write_text(rewritten, encoding="utf-8")
        (mirror / "src/lib.rs").write_text("pub fn use_dependency() { candidate_dependency::value(); }\n", encoding="utf-8")
        (mirror / "Cargo.lock").write_bytes((candidate / "Cargo.lock").read_bytes())
        mirrored_metadata = subprocess.run(
            ["cargo", "metadata", "--locked", "--offline", "--format-version", "1", "--manifest-path", str(mirror_manifest)],
            cwd=candidate, text=True, capture_output=True,
        )
        if mirrored_metadata.returncode:
            raise CheckError("mirrored relative-path fixture metadata failed: " + mirrored_metadata.stderr.strip())
        actual = json.loads(mirrored_metadata.stdout)
        dependency = next(
            (package for package in actual["packages"] if package["name"] == "candidate-dependency"),
            None,
        )
        expected_manifest = local_dependency / "Cargo.toml"
        if dependency is None or Path(dependency["manifest_path"]).resolve() != expected_manifest.resolve():
            raise CheckError("mirrored dependency did not resolve to its candidate metadata manifest")
        print("PASS Cargo mirror fixture: relative dependency resolves to candidate package")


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
            try: extract(path, "sample.md")
            except CheckError as error:
                if expected not in str(error) or "sample.md:" not in str(error): raise CheckError(f"parser case {name} reported an unexpected error: {error}") from error
            else: raise CheckError(f"parser case {name} unexpectedly passed")
            print(f"PASS parser negative case: {name}")

def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    parser.add_argument("--parser-self-test", action="store_true")
    parser.add_argument("--config-self-test", action="store_true")
    parser.add_argument("--manifest-self-test", action="store_true")
    arguments = parser.parse_args()
    if arguments.parser_self_test: parser_self_test(); return 0
    if arguments.config_self_test: config_self_test(); return 0
    if arguments.manifest_self_test:
        try:
            manifest_self_test()
            return 0
        except (OSError, KeyError, ValueError, CheckError) as error:
            print(f"error: {error}", file=sys.stderr)
            return 1
    root = arguments.root.resolve()
    project_root = Path(__file__).resolve().parent.parent
    try:
        examples = [(relative, *extract(root / relative, relative)) for relative in DOCUMENTS]
        env = os.environ.copy()
        env.setdefault("CARGO_TARGET_DIR", str(project_root / "target"))
        rustc = shlex.split(env.get("RUSTC", "rustc"))
        rustc_info = subprocess.run([*rustc, "-vV"], cwd=project_root, env=env, text=True, capture_output=True)
        if rustc_info.returncode: raise CheckError(rustc_info.stderr.strip() or "rustc -vV failed")
        host = next((line.removeprefix("host: ") for line in rustc_info.stdout.splitlines() if line.startswith("host: ")), None)
        if host is None: raise CheckError("selected rustc did not report a host triple")
        native, target_source = resolve_targets(project_root, env, host)
        if not native:
            print(f"SKIP native Markdown execution: Cargo build.target from {target_source} excludes rustc host {host}", file=sys.stderr)
            return 0
        manifest = project_root / "Cargo.toml"
        lock = project_root / "Cargo.lock"
        metadata = subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1", "--no-default-features", "--features", "converter,json", "--manifest-path", str(manifest)], cwd=project_root, env=env, text=True, capture_output=True)
        if metadata.returncode: raise CheckError(metadata.stderr.strip() or "cargo metadata failed")
        candidate = json.loads(metadata.stdout)
        root_id = candidate.get("resolve", {}).get("root")
        package = next((pkg for pkg in candidate["packages"] if pkg["id"] == root_id), None)
        if package is None or package["name"] != "qubit-datatype" or Path(package["manifest_path"]).resolve() != manifest.resolve(): raise CheckError("candidate metadata root is not the project qubit-datatype package")
        expected_features = {"converter", "duration", "json"}
        root_node = next((node for node in candidate["resolve"]["nodes"] if node["id"] == root_id), None)
        if root_node is None or set(root_node["features"]) != expected_features: raise CheckError(f"candidate metadata feature mismatch: {sorted(root_node['features']) if root_node else 'missing'}")
        with tempfile.TemporaryDirectory(prefix="markdown-cargo-package-") as directory:
            temp = Path(directory)
            src = temp / "src"; src.mkdir()
            dependency_path = manifest.parent
            mirror_manifest = mirror_dependency_paths(
                manifest.read_text(encoding="utf-8"), manifest.parent, candidate["packages"]
            )
            for target_dir in ("examples", "benches", "tests"):
                if (dependency_path / target_dir).is_dir():
                    (temp / target_dir).symlink_to(dependency_path / target_dir, target_is_directory=True)
            mirror_manifest = mirror_manifest.replace("[lib]\n", "[lib]\npath = " + json.dumps(str(dependency_path / "src/lib.rs")) + "\n", 1)
            mirror_manifest += "\n" + ''.join(
                f'[[bin]]\nname = "example-{i}"\npath = ' + json.dumps(str(src / f"example-{i}.rs")) + '\n\n'
                for i in range(len(examples))
            )
            (temp / "Cargo.toml").write_text(mirror_manifest, encoding="utf-8")
            if not lock.is_file(): raise CheckError(f"candidate Cargo.lock is not readable: {lock}")
            (temp / "Cargo.lock").write_bytes(lock.read_bytes())
            for index, (relative, line, source) in enumerate(examples):
                wrapped = source if re.search(r"\bfn\s+main\s*\(", source) else f"fn main() {{\n{source}\n}}\n"
                (src / f"example-{index}.rs").write_text(wrapped, encoding="utf-8")
            package_metadata = subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1", "--manifest-path", str(temp / "Cargo.toml"), "--no-default-features", "--features", "converter,json"], cwd=project_root, env=env, text=True, capture_output=True)
            if package_metadata.returncode: raise CheckError("temporary Cargo package changed the candidate lock/dependency graph: " + package_metadata.stderr.strip())
            external = json.loads(package_metadata.stdout)
            external_root = external.get("resolve", {}).get("root")
            temp_pkg = next((pkg for pkg in external["packages"] if pkg["id"] == external_root), None)
            datatype = [pkg for pkg in external["packages"] if pkg["name"] == "qubit-datatype"]
            if temp_pkg is None or temp_pkg["name"] != "qubit-datatype" or Path(temp_pkg["manifest_path"]).resolve() != (temp / "Cargo.toml").resolve(): raise CheckError("temporary Cargo package identity or manifest path is invalid")
            mirror_root_node = next(
                (node for node in external["resolve"]["nodes"] if node["id"] == external_root),
                None,
            )
            if mirror_root_node is None or set(mirror_root_node["features"]) != expected_features:
                raise CheckError("temporary package feature set differs from candidate package features")
            candidate_deps = {
                (pkg["name"], pkg["version"]): (
                    pkg.get("source"), str(Path(pkg["manifest_path"]).resolve())
                )
                for pkg in candidate["packages"]
                if pkg["id"] != root_id
            }
            external_deps = {
                (pkg["name"], pkg["version"]): (
                    pkg.get("source"), str(Path(pkg["manifest_path"]).resolve())
                )
                for pkg in external["packages"]
                if pkg["id"] != external_root
            }
            if candidate_deps != external_deps:
                raise CheckError(
                    "temporary package dependency paths or lock graph differ from candidate metadata"
                )
            command = ["cargo", "build", "--locked", "--manifest-path", str(temp / "Cargo.toml"), "--no-default-features", "--features", "converter,json", "--target", host, "--message-format=json"]
            built = subprocess.run(command, cwd=project_root, env=env, text=True, capture_output=True)
            if built.returncode: raise CheckError(built.stderr.strip() or built.stdout.strip() or "Cargo build failed")
            records = [json.loads(line) for line in built.stdout.splitlines() if line.startswith("{")]
            for index, (relative, line, _) in enumerate(examples):
                name = f"example-{index}"
                matches = [Path(record["executable"]) for record in records if record.get("reason") == "compiler-artifact" and record.get("target", {}).get("name") == name and record.get("executable")]
                if len(matches) != 1: raise CheckError(f"Cargo did not report exactly one executable for {name}")
                run = subprocess.run([str(matches[0])], cwd=project_root, env=env, text=True, capture_output=True)
                if run.returncode: raise CheckError(f"{relative}:{line}: example exited {run.returncode}: {run.stderr.strip()}")
                print(f"PASS {relative}:{line}")
        return 0
    except (OSError, KeyError, ValueError, CheckError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except CheckError as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
