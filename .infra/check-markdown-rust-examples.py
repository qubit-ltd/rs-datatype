#!/usr/bin/env python3
"""Compile and run the explicitly marked Rust examples in project Markdown."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - fail closed on older Python.
    tomllib = None

MARKER_PREFIX = "<!-- rust-example-test: "
MARKER_SUFFIX = " -->"
REQUIRED_ORACLE_TOOLCHAIN = "1.94.0"
DOCUMENTS = (
    "README.md",
    "README.zh_CN.md",
    "doc/user_guide.md",
    "doc/user_guide.zh_CN.md",
    "doc/design.md",
    "doc/design.zh_CN.md",
)
EXAMPLES = {
    "README.md": {"deployment": ("converter",)},
    "README.zh_CN.md": {"deployment": ("converter",)},
    "doc/user_guide.md": {
        "deployment": ("converter",),
        "big-integer-limits": ("converter", "big-integer"),
        "duration-serde": ("duration",),
        "json-diagnostics": ("converter", "json"),
        "structured-depth": ("converter", "json"),
    },
    "doc/user_guide.zh_CN.md": {
        "deployment": ("converter",),
        "big-integer-limits": ("converter", "big-integer"),
        "duration-serde": ("duration",),
        "json-diagnostics": ("converter", "json"),
        "structured-depth": ("converter", "json"),
    },
    "doc/design.md": {"structured-depth": ("converter", "json")},
    "doc/design.zh_CN.md": {"structured-depth": ("converter", "json")},
}


class CheckError(Exception):
    pass


def _toolchain_command(tool: str, *arguments: str) -> list[str]:
    """Run a tool from the repository's pinned toolchain, independent of cwd."""
    return ["rustup", "run", REQUIRED_ORACLE_TOOLCHAIN, tool, *arguments]


def _oracle_environment() -> dict[str, str]:
    """Select the pinned toolchain for rustup proxies invoked by Cargo."""
    env = os.environ.copy()
    env["RUSTUP_TOOLCHAIN"] = REQUIRED_ORACLE_TOOLCHAIN
    env.pop("RUSTC", None)
    return env


def _validate_oracle_toolchain(env: dict[str, str]) -> tuple[str, str]:
    """Require the pinned rustc and Cargo versions and return host/version."""
    if shutil.which("rustup") is None:
        raise CheckError(
            f"required Rust/Cargo toolchain {REQUIRED_ORACLE_TOOLCHAIN} is unavailable: rustup is not on PATH"
        )
    try:
        rustc_info = subprocess.run(
            _toolchain_command("rustc", "-vV"), env=env, text=True, capture_output=True
        )
    except OSError as error:
        raise CheckError(
            f"required Rust toolchain {REQUIRED_ORACLE_TOOLCHAIN} is unavailable: {error}"
        ) from error
    if rustc_info.returncode:
        detail = rustc_info.stderr.strip() or rustc_info.stdout.strip()
        raise CheckError(
            f"required Rust toolchain {REQUIRED_ORACLE_TOOLCHAIN} is unavailable: {detail}"
        )
    rustc_version = rustc_info.stdout.splitlines()[0] if rustc_info.stdout.splitlines() else ""
    if rustc_version.split()[:2] != ["rustc", REQUIRED_ORACLE_TOOLCHAIN]:
        raise CheckError(
            f"required rustc {REQUIRED_ORACLE_TOOLCHAIN}, but oracle reported {rustc_version or 'no version'}"
        )
    host = next(
        (line.removeprefix("host: ") for line in rustc_info.stdout.splitlines() if line.startswith("host: ")),
        None,
    )
    if host is None:
        raise CheckError("pinned rustc did not report a host triple")

    try:
        cargo_version = subprocess.run(
            _toolchain_command("cargo", "--version"), env=env, text=True, capture_output=True
        )
    except OSError as error:
        raise CheckError(
            f"required Cargo toolchain {REQUIRED_ORACLE_TOOLCHAIN} is unavailable: {error}"
        ) from error
    if cargo_version.returncode:
        detail = cargo_version.stderr.strip() or cargo_version.stdout.strip()
        raise CheckError(
            f"required Cargo toolchain {REQUIRED_ORACLE_TOOLCHAIN} is unavailable: {detail}"
        )
    reported_cargo_version = cargo_version.stdout.strip()
    if reported_cargo_version.split()[:2] != ["cargo", REQUIRED_ORACLE_TOOLCHAIN]:
        raise CheckError(
            f"required Cargo {REQUIRED_ORACLE_TOOLCHAIN}, but oracle reported "
            f"{reported_cargo_version or 'no version'}"
        )
    return host, reported_cargo_version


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
    merged_is_array: bool | None = None
    source = "Cargo default host target"
    for config_path in config_paths:
        for values, config_source, is_array in _config_target_entries(config_path, set()):
            if merged_is_array is not None and is_array != merged_is_array:
                earlier_type = "array" if merged_is_array else "string"
                later_type = "array" if is_array else "string"
                raise CheckError(
                    "Cargo build.target type conflict: "
                    f"{source} provides a {earlier_type}, but {config_source} provides a "
                    f"{later_type}; Cargo rejects merging a {later_type} into a {earlier_type}"
                )
            if is_array and merged_is_array is True:
                merged.extend(values)
            else:
                merged = values.copy()
                merged_is_array = is_array
            source = config_source
    # Cargo still loads and validates every config and include when the target
    # is selected through the environment. Apply that higher-priority value only
    # after config resolution has succeeded.
    if "CARGO_BUILD_TARGET" in env:
        value = env["CARGO_BUILD_TARGET"]
        if not value.strip():
            raise CheckError("CARGO_BUILD_TARGET is empty; cannot safely resolve Cargo target")
        return [value], "CARGO_BUILD_TARGET"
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
        # The configured cross target must be selected independently of the
        # simulated host. In particular, the AArch64 sample must not become
        # native merely because the runner itself is AArch64.
        for simulated_host in ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"):
            cross_target = next(
                target
                for target in ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu")
                if target != simulated_host
            )
            resolver_cases = (
                ("pure cross", f'[build]\ntarget = ["{cross_target}"]\n', {}, False),
                ("environment cross override", f'[build]\ntarget = "{simulated_host}"\n', {"CARGO_BUILD_TARGET": cross_target}, False),
                ("host plus cross", f'[build]\ntarget = ["{simulated_host}", "{cross_target}"]\n', {}, True),
            )
            for name, content, overrides, expected in resolver_cases:
                write(config, content)
                case_env = {"CARGO_HOME": str(home), **overrides}
                selected, _ = configured_target(project, case_env)
                should_run, _ = resolve_targets(project, case_env, simulated_host)
                if should_run != expected or cross_target not in selected:
                    raise CheckError(
                        f"config case {name} for host {simulated_host} selected {selected}, run={should_run}"
                    )
                print(f"PASS Cargo config case: {name} (host {simulated_host}, cross {cross_target})")
            write(config, f'include = ["included.toml"]\n')
            write(project / ".cargo" / "included.toml", f'[build]\ntarget = ["{cross_target}"]\n')
            selected, _ = configured_target(project, {"CARGO_HOME": str(home)})
            if selected != [cross_target] or resolve_targets(project, {"CARGO_HOME": str(home)}, simulated_host)[0]:
                raise CheckError(f"included cross target collided with host {simulated_host}: {selected}")
            print(f"PASS Cargo config case: included cross array (host {simulated_host}, cross {cross_target})")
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

        # Exercise the merge contract against Cargo itself from outside the
        # repository, so these fixtures run as part of the normal project hook.
        oracle_env = _oracle_environment()
        host, cargo_version = _validate_oracle_toolchain(oracle_env)
        cargo_command = _toolchain_command("cargo")
        print(f"Cargo config oracle: {cargo_version}")

        oracle_root = root / "oracle"
        (oracle_root / "src").mkdir(parents=True)
        (oracle_root / ".cargo").mkdir()
        oracle_home = root / "oracle-home"
        oracle_home.mkdir()
        (oracle_root / "Cargo.toml").write_text(
            '[package]\nname = "markdown-config-oracle"\nversion = "0.1.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        (oracle_root / "src/main.rs").write_text("fn main() {}\n", encoding="utf-8")
        oracle_env["CARGO_HOME"] = str(oracle_home)
        oracle_env.pop("CARGO_BUILD_TARGET", None)
        lock = subprocess.run(
            [*cargo_command, "generate-lockfile", "--offline", "--manifest-path", str(oracle_root / "Cargo.toml")],
            cwd=oracle_root, env=oracle_env, text=True, capture_output=True,
        )
        if lock.returncode:
            raise CheckError("Cargo config oracle could not create a locked fixture: " + lock.stderr.strip())

        def cargo_oracle(label: str, env: dict[str, str], native: bool, expect_merge_error: bool = False) -> None:
            metadata = subprocess.run(
                [*cargo_command, "metadata", "--locked", "--format-version", "1", "--manifest-path", str(oracle_root / "Cargo.toml")],
                cwd=oracle_root, env=env, text=True, capture_output=True,
            )
            diagnostics = metadata.stderr
            if expect_merge_error:
                if metadata.returncode == 0 or "failed to merge key `target`" not in diagnostics:
                    raise CheckError(f"Cargo metadata did not diagnose {label}: {diagnostics.strip()}")
                native_check = subprocess.run(
                    [*cargo_command, "check", "--locked", "--manifest-path", str(oracle_root / "Cargo.toml"), "--target", host],
                    cwd=oracle_root, env=env, text=True, capture_output=True,
                )
                if native_check.returncode == 0 or "failed to merge key `target`" not in native_check.stderr:
                    raise CheckError(f"Cargo native command did not diagnose {label}: {native_check.stderr.strip()}")
                return
            if metadata.returncode:
                raise CheckError(f"Cargo metadata rejected legal config {label}: {metadata.stderr.strip()}")
            if native:
                native_check = subprocess.run(
                    [*cargo_command, "check", "--locked", "--manifest-path", str(oracle_root / "Cargo.toml"), "--target", host],
                    cwd=oracle_root, env=env, text=True, capture_output=True,
                )
                if native_check.returncode:
                    raise CheckError(f"Cargo native command rejected legal config {label}: {native_check.stderr.strip()}")

        # Mirror Cargo's two distinct merge rules and ensure env selection does
        # not hide a bad included layer, even when that environment target is cross.
        oracle_cross = next(
            target for target in ("x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu") if target != host
        )
        for label, earlier, later in (
            ("string then array", f'target = "{oracle_cross}"', f'target = ["{host}"]'),
            ("array then string", f'target = ["{oracle_cross}"]', f'target = "{host}"'),
            ("empty array then string", 'target = []', f'target = "{host}"'),
        ):
            write(oracle_root / "included.toml", f"[build]\n{earlier}\n")
            write(oracle_root / ".cargo" / "config.toml", f'include = ["../included.toml"]\n[build]\n{later}\n')
            for env_target in (None, "aarch64-unknown-linux-gnu"):
                merged_env = oracle_env.copy()
                if env_target is not None:
                    merged_env["CARGO_BUILD_TARGET"] = env_target
                try:
                    configured_target(oracle_root, merged_env)
                except CheckError as error:
                    if "build.target type conflict" not in str(error):
                        raise
                else:
                    raise CheckError(f"config resolver accepted invalid {label} include layers")
                cargo_oracle(f"{label} include layers", merged_env, native=False, expect_merge_error=True)
            print(f"PASS Cargo config type conflict: {label}, including env-selected cross target")

        # Cargo config layers of the same kind retain the existing legal cases;
        # each native case receives a locked metadata and real native check.
        legal_oracle_cases = (
            ("default", None, None),
            ("explicit host", None, f'[build]\ntarget = "{host}"\n'),
            ("host tuple", None, '[build]\ntarget = "host-tuple"\n'),
            ("empty array", None, '[build]\ntarget = []\n'),
            ("host plus cross", None, f'[build]\ntarget = ["{host}", "{oracle_cross}"]\n'),
            ("pure cross", None, f'[build]\ntarget = ["{oracle_cross}"]\n'),
            ("included arrays", f'[build]\ntarget = ["{host}"]\n', f'[build]\ntarget = ["{oracle_cross}"]\n'),
        )
        for name, included_content, local_content in legal_oracle_cases:
            config_path = oracle_root / ".cargo" / "config.toml"
            include_path = oracle_root / "included.toml"
            if included_content is None:
                include_path.unlink(missing_ok=True)
                config_path.write_text(local_content or "", encoding="utf-8")
            else:
                include_path.write_text(included_content, encoding="utf-8")
                config_path.write_text(f'include = ["../included.toml"]\n{local_content}', encoding="utf-8")
            legal_env = oracle_env.copy()
            should_run, _ = configured_target(oracle_root, legal_env)
            expected_native = name != "pure cross"
            selected_native, _ = resolve_targets(oracle_root, legal_env, host)
            if selected_native != expected_native or ("host-tuple" in should_run or host in should_run) != expected_native:
                raise CheckError(f"config fixture {name} selected unexpected targets: {should_run}")
            cargo_oracle(name, legal_env, native=expected_native)
            print(f"PASS Cargo oracle config: {name}")
        (oracle_home / "config.toml").write_text('[build]\ntarget = "aarch64-unknown-linux-gnu"\n', encoding="utf-8")
        (oracle_root / ".cargo" / "config.toml").write_text(f'[build]\ntarget = "{host}"\n', encoding="utf-8")
        priority_env = oracle_env.copy()
        selected, _ = configured_target(oracle_root, priority_env)
        if selected != [host]:
            raise CheckError(f"project Cargo config did not override Cargo home config: {selected}")
        cargo_oracle("Cargo home/project priority", priority_env, native=True)
        print("PASS Cargo config oracle: Cargo home/project priority")
        # CARGO_BUILD_TARGET has higher precedence, but included layers are still
        # parsed and merged before the Markdown gate decides whether to skip.
        (oracle_root / "included.toml").write_text(f'[build]\ntarget = "{host}"\n', encoding="utf-8")
        (oracle_root / ".cargo" / "config.toml").write_text('include = ["../included.toml"]\n', encoding="utf-8")
        env_cross = oracle_env.copy()
        env_cross["CARGO_BUILD_TARGET"] = oracle_cross
        if resolve_targets(oracle_root, env_cross, host)[0]:
            raise CheckError("non-native CARGO_BUILD_TARGET should skip Markdown examples")
        cargo_oracle("non-native environment target", env_cross, native=False)
        print("PASS Cargo config env target: include is validated before non-native skip")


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
                expected_manifest = candidate_directory / "Cargo.toml"
                if not expected_manifest.is_file():
                    raise CheckError(
                        f"relative dependency path {match.group('path')!r} does not resolve "
                        "to a package in candidate Cargo metadata or on disk"
                    )
                # Cargo metadata omits inactive optional dependencies. Keep their
                # paths anchored to the candidate when mirroring the manifest.
                return match.group("prefix") + json.dumps(str(candidate_directory))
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
    oracle_env = _oracle_environment()
    _validate_oracle_toolchain(oracle_env)
    cargo_command = _toolchain_command("cargo")
    with tempfile.TemporaryDirectory(prefix="markdown-cargo-path-fixture-") as directory:
        root = Path(directory)
        candidate = root / "candidate"
        local_dependency = root / "candidate-dependency"
        inactive_dependency = root / "inactive-dependency"
        mirror = root / "external" / "mirror"
        for package_dir in (candidate, local_dependency, inactive_dependency, mirror):
            (package_dir / "src").mkdir(parents=True)
        (local_dependency / "Cargo.toml").write_text(
            '[package]\nname = "candidate-dependency"\nversion = "0.1.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        (local_dependency / "src/lib.rs").write_text("pub fn value() {}\n", encoding="utf-8")
        (inactive_dependency / "Cargo.toml").write_text(
            '[package]\nname = "inactive-dependency"\nversion = "0.1.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        (inactive_dependency / "src/lib.rs").write_text("pub fn unused() {}\n", encoding="utf-8")
        candidate_manifest = candidate / "Cargo.toml"
        candidate_manifest.write_text(
            '[package]\nname = "synthetic-candidate"\nversion = "0.1.0"\nedition = "2024"\n\n'
            '[dependencies]\ncandidate-dependency = { path = "../candidate-dependency" }\n'
            'inactive-dependency = { path = "../inactive-dependency", optional = true }\n',
            encoding="utf-8",
        )
        (candidate / "src/lib.rs").write_text("pub fn use_dependency() { candidate_dependency::value(); }\n", encoding="utf-8")
        metadata = subprocess.run(
            [*cargo_command, "metadata", "--offline", "--format-version", "1", "--manifest-path", str(candidate_manifest)],
            cwd=candidate, env=oracle_env, text=True, capture_output=True,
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
            [*cargo_command, "metadata", "--locked", "--offline", "--format-version", "1", "--manifest-path", str(mirror_manifest)],
            cwd=candidate, env=oracle_env, text=True, capture_output=True,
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


def _marker_name(line: str) -> str | None:
    stripped = line.strip()
    if not (stripped.startswith(MARKER_PREFIX) and stripped.endswith(MARKER_SUFFIX)):
        return None
    return stripped[len(MARKER_PREFIX) : -len(MARKER_SUFFIX)].strip()


def extract(path: Path, relative: str) -> list[tuple[str, int, str]]:
    lines = path.read_text(encoding="utf-8").splitlines()
    expected = EXAMPLES.get(relative)
    if expected is None:
        raise CheckError(f"{relative}:1: no named example inventory is configured")
    results: list[tuple[str, int, str]] = []
    seen: set[str] = set()
    for marker_index, content in enumerate(lines):
        name = _marker_name(content)
        if name is None:
            continue
        start = marker_index + 3
        if not name:
            raise CheckError(f"{relative}:{marker_index + 1}: marker name is empty")
        if name in seen:
            raise CheckError(f"{relative}:{marker_index + 1}: duplicate named marker {name!r}")
        seen.add(name)
        if name not in expected:
            raise CheckError(f"{relative}:{marker_index + 1}: unknown named marker {name!r}")
        if marker_index + 1 >= len(lines) or lines[marker_index + 1].strip() != "```rust":
            raise CheckError(f"{relative}:{start}: marker {name!r} must be followed by an independent Rust fence")
        closing = next(
            (index for index in range(marker_index + 2, len(lines)) if lines[index].strip() == "```"),
            None,
        )
        if closing is None:
            raise CheckError(f"{relative}:{start}: Rust fence for marker {name!r} is not closed")
        results.append((name, start, "\n".join(lines[marker_index + 2 : closing]) + "\n"))
    missing = set(expected) - seen
    if missing:
        name = sorted(missing)[0]
        line = next((i + 1 for i, content in enumerate(lines) if content.strip() == "```rust"), 1)
        raise CheckError(f"{relative}:{line}: missing named marker {name!r}")
    return results


def parser_self_test() -> None:
    cases = {
        "missing": ("text\n", "missing named marker"),
        "duplicate": (f"{MARKER_PREFIX}deployment{MARKER_SUFFIX}\n```rust\nx\n```\n{MARKER_PREFIX}deployment{MARKER_SUFFIX}\n```rust\ny\n```\n", "duplicate named marker"),
        "wrong_type": (f"{MARKER_PREFIX}deployment{MARKER_SUFFIX}\n```text\nx\n```\n", "followed by an independent Rust fence"),
        "unclosed": (f"{MARKER_PREFIX}deployment{MARKER_SUFFIX}\n```rust\nx\n", "not closed"),
    }
    with tempfile.TemporaryDirectory(prefix="markdown-rust-parser-") as directory:
        path = Path(directory) / "sample.md"
        for name, (content, expected) in cases.items():
            path.write_text(content, encoding="utf-8")
            original = EXAMPLES.get("sample.md")
            EXAMPLES["sample.md"] = {"deployment": ("converter",)}
            try: extract(path, "sample.md")
            except CheckError as error:
                if expected not in str(error) or "sample.md:" not in str(error): raise CheckError(f"parser case {name} reported an unexpected error: {error}") from error
            else: raise CheckError(f"parser case {name} unexpectedly passed")
            finally:
                if original is None: EXAMPLES.pop("sample.md", None)
                else: EXAMPLES["sample.md"] = original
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
    try:
        config_self_test()
    except (OSError, KeyError, ValueError, CheckError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    root = arguments.root.resolve()
    project_root = Path(__file__).resolve().parent.parent
    try:
        examples = [
            (relative, name, line, source, EXAMPLES[relative][name])
            for relative in DOCUMENTS
            for name, line, source in extract(root / relative, relative)
        ]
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
        groups: dict[tuple[str, ...], list[tuple[str, str, int, str, tuple[str, ...]]]] = {}
        for example in examples:
            groups.setdefault(example[4], []).append(example)
        if not lock.is_file(): raise CheckError(f"candidate Cargo.lock is not readable: {lock}")
        for feature_set, group in groups.items():
            feature_arg = ",".join(feature_set)
            metadata = subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1", "--no-default-features", "--features", feature_arg, "--manifest-path", str(manifest)], cwd=project_root, env=env, text=True, capture_output=True)
            if metadata.returncode: raise CheckError(metadata.stderr.strip() or f"cargo metadata failed for {feature_arg}")
            candidate = json.loads(metadata.stdout)
            root_id = candidate.get("resolve", {}).get("root")
            package = next((pkg for pkg in candidate["packages"] if pkg["id"] == root_id), None)
            if package is None or package["name"] != "qubit-datatype" or Path(package["manifest_path"]).resolve() != manifest.resolve(): raise CheckError("candidate metadata root is not the project qubit-datatype package")
            expected_features = set(feature_set)
            if "converter" in expected_features: expected_features.add("duration")
            root_node = next((node for node in candidate["resolve"]["nodes"] if node["id"] == root_id), None)
            if root_node is None or set(root_node["features"]) != expected_features: raise CheckError(f"candidate metadata feature mismatch for {feature_arg}: {sorted(root_node['features']) if root_node else 'missing'}")
            with tempfile.TemporaryDirectory(prefix="markdown-cargo-package-") as directory:
                temp = Path(directory)
                src = temp / "src"; src.mkdir()
                dependency_path = manifest.parent
                mirror_manifest = mirror_dependency_paths(manifest.read_text(encoding="utf-8"), manifest.parent, candidate["packages"])
                for target_dir in ("examples", "benches", "tests"):
                    if (dependency_path / target_dir).is_dir(): (temp / target_dir).symlink_to(dependency_path / target_dir, target_is_directory=True)
                mirror_manifest = mirror_manifest.replace("[lib]\n", "[lib]\npath = " + json.dumps(str(dependency_path / "src/lib.rs")) + "\n", 1)
                mirror_manifest += "\n" + ''.join(f'[[example]]\nname = "example-{i}"\npath = ' + json.dumps(str(src / f"example-{i}.rs")) + '\n\n' for i in range(len(group)))
                (temp / "Cargo.toml").write_text(mirror_manifest, encoding="utf-8")
                (temp / "Cargo.lock").write_bytes(lock.read_bytes())
                for index, (relative, _, line, source, _) in enumerate(group):
                    wrapped = source if re.search(r"\bfn\s+main\s*\(", source) else f"fn main() {{\n{source}\n}}\n"
                    (src / f"example-{index}.rs").write_text(wrapped, encoding="utf-8")
                package_metadata = subprocess.run(["cargo", "metadata", "--locked", "--format-version", "1", "--manifest-path", str(temp / "Cargo.toml"), "--no-default-features", "--features", feature_arg], cwd=project_root, env=env, text=True, capture_output=True)
                if package_metadata.returncode: raise CheckError("temporary Cargo package changed the candidate lock/dependency graph: " + package_metadata.stderr.strip())
                external = json.loads(package_metadata.stdout)
                external_root = external.get("resolve", {}).get("root")
                temp_pkg = next((pkg for pkg in external["packages"] if pkg["id"] == external_root), None)
                if temp_pkg is None or temp_pkg["name"] != "qubit-datatype" or Path(temp_pkg["manifest_path"]).resolve() != (temp / "Cargo.toml").resolve(): raise CheckError("temporary package identity or manifest path is invalid")
                mirror_root_node = next((node for node in external["resolve"]["nodes"] if node["id"] == external_root), None)
                if mirror_root_node is None or set(mirror_root_node["features"]) != expected_features: raise CheckError("temporary package feature set differs from candidate package features")
                candidate_deps = {(pkg["name"], pkg["version"]): (pkg.get("source"), str(Path(pkg["manifest_path"]).resolve())) for pkg in candidate["packages"] if pkg["id"] != root_id}
                external_deps = {(pkg["name"], pkg["version"]): (pkg.get("source"), str(Path(pkg["manifest_path"]).resolve())) for pkg in external["packages"] if pkg["id"] != external_root}
                if candidate_deps != external_deps: raise CheckError("temporary package dependency paths or lock graph differ from candidate metadata")
                for index, (relative, _, line, _, _) in enumerate(group):
                    name = f"example-{index}"
                    command = ["cargo", "build", "--locked", "--manifest-path", str(temp / "Cargo.toml"), "--no-default-features", "--features", feature_arg, "--target", host, "--message-format=json", "--example", name]
                    built = subprocess.run(command, cwd=project_root, env=env, text=True, capture_output=True)
                    if built.returncode:
                        diagnostics = [
                            json.loads(output_line).get("message", {}).get("rendered", "")
                            for output_line in built.stdout.splitlines()
                            if output_line.startswith("{")
                            and json.loads(output_line).get("reason") == "compiler-message"
                        ]
                        detail = "\n".join(item for item in diagnostics if item).strip()
                        if not detail: detail = built.stderr.strip() or built.stdout.strip() or "Cargo build failed"
                        generated_line = re.search(r"-->\s+src/example-\d+\.rs:(\d+):", detail)
                        source_is_wrapped = not re.search(r"\bfn\s+main\s*\(", group[index][3])
                        source_line = int(generated_line.group(1)) - int(source_is_wrapped) if generated_line else 1
                        markdown_line = line + source_line - 1
                        raise CheckError(f"{relative}:{markdown_line}: compilation failed with features {feature_arg}: {detail}")
                    records = [json.loads(output_line) for output_line in built.stdout.splitlines() if output_line.startswith("{")]
                    matches = [Path(record["executable"]) for record in records if record.get("reason") == "compiler-artifact" and record.get("target", {}).get("name") == name and record.get("executable")]
                    if len(matches) != 1: raise CheckError(f"{relative}:{line}: Cargo did not report exactly one executable for {name}")
                    run = subprocess.run([str(matches[0])], cwd=project_root, env=env, text=True, capture_output=True)
                    if run.returncode: raise CheckError(f"{relative}:{line}: example exited {run.returncode}: {run.stderr.strip()}")
                    print(f"PASS {relative}:{line} ({feature_arg})")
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
