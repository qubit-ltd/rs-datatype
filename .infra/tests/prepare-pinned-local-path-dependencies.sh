#!/usr/bin/env bash
set -euo pipefail

project_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
fixture=$(mktemp -d "${TMPDIR:-/tmp}/datatype-pinned-source.XXXXXX")
trap 'rm -rf -- "$fixture"' EXIT
mock_bin="$fixture/bin"
project="$fixture/project"
mkdir -p "$mock_bin" "$project/.infra/lib" "$project/.infra/ci"
ln -s "$project_root/.infra/lib/prepare-pinned-local-path-dependencies.sh" \
    "$project/.infra/lib/prepare-pinned-local-path-dependencies.sh"
ln -s "$project_root/.infra/bootstrap.sh" "$project/.infra/bootstrap.sh"
ln -s "$project_root/.infra/check-fuzz-lock.sh" "$project/.infra/check-fuzz-lock.sh"
printf '../rs-json\thttps://github.com/qubit-ltd/rs-json\t2f9318f870d08cedc9baa37b59576bb781d1124c\n' \
    >"$project/.infra/ci/local-path-dependencies.tsv"

cat >"$mock_bin/git" <<'MOCK_GIT'
#!/usr/bin/env bash
set -euo pipefail
[[ "$1" == -C ]] || exit 90
path=$2
shift 2
command=$1
shift
printf '%s\n' "$command $*" >>"$FIXTURE_GIT_LOG"
printf 'GIT %s\n' "$command $*" >>"$FIXTURE_ORDER_LOG"
case "$command" in
    init) mkdir -p "$path/.git" ;;
    remote)
        if [[ "$1" == get-url ]]; then
            if [[ "$FIXTURE_GIT_MODE" == wrong-origin ]]; then
                printf '%s\n' https://github.com/other/rs-json.git
            else
                printf '%s\n' git@github.com:qubit-ltd/rs-json.git
            fi
        fi
        ;;
    fetch) ;;
    checkout) ;;
    rev-parse)
        if [[ "$1" == --show-toplevel ]]; then
            (cd "$path" && pwd -P)
        elif [[ "$FIXTURE_GIT_MODE" == wrong-sha ]]; then
            printf '%s\n' 6af0906
        else
            printf '%s\n' "$FIXTURE_EXPECTED_SHA"
        fi
        ;;
    status)
        if [[ "$FIXTURE_GIT_MODE" == dirty ]]; then printf '%s\n' ' M tracked.rs'; fi
        ;;
    *) echo "unexpected mocked git command: $command $*" >&2; exit 91 ;;
esac
MOCK_GIT
cat >"$mock_bin/cargo" <<'MOCK_CARGO'
#!/usr/bin/env bash
printf '%s\n' invoked >>"$FIXTURE_CARGO_LOG"
printf '%s\n' CARGO >>"$FIXTURE_ORDER_LOG"
exit 92
MOCK_CARGO
chmod +x "$mock_bin/git" "$mock_bin/cargo"

export PATH="$mock_bin:$PATH"
export FIXTURE_EXPECTED_SHA=2f9318f870d08cedc9baa37b59576bb781d1124c
export FIXTURE_GIT_LOG="$fixture/git.log"
export FIXTURE_CARGO_LOG="$fixture/cargo.log"
export FIXTURE_ORDER_LOG="$fixture/order.log"
shared="$fixture/shared-infra"
mkdir -p "$shared/.infra/lib"
cat >"$shared/.infra/lib/prepare-local-path-dependencies.sh" <<'STUB_PREPARE'
#!/usr/bin/env bash
printf '%s\n' SOURCE_HELPER >>"$FIXTURE_ORDER_LOG"
exit 0
STUB_PREPARE
cat >"$shared/.infra/lib/infra-tool.sh" <<'STUB_INFRA'
#!/usr/bin/env bash
printf '%s\n' invoked >"$FIXTURE_INFRA_LOG"
STUB_INFRA
cat >"$mock_bin/rs-infra-tools" <<'STUB_MANAGER'
#!/usr/bin/env bash
printf '%s\n' "$*" >>"$FIXTURE_MANAGER_LOG"
printf '%s\n' TOOL >>"$FIXTURE_ORDER_LOG"
STUB_MANAGER
cat >"$shared/.infra/lib/cleanup-build-artifacts.sh" <<'STUB_CLEANUP'
cleanup_build_artifacts() { :; }
STUB_CLEANUP
cat >"$shared/.infra/lib/coverage-report.sh" <<'STUB_COVERAGE'
#!/usr/bin/env bash
exit 0
STUB_COVERAGE
chmod +x "$shared/.infra/lib/prepare-local-path-dependencies.sh" \
    "$shared/.infra/lib/infra-tool.sh" "$shared/.infra/lib/coverage-report.sh" \
    "$mock_bin/rs-infra-tools"
export RS_INFRA_SHARED_ROOT="$shared"
export RS_INFRA_TOOLS_BIN="$mock_bin/rs-infra-tools"
export RS_INFRA_CACHE_DIR="$fixture/cache"
export FIXTURE_MANAGER_LOG="$fixture/manager.log"
export FIXTURE_INFRA_LOG="$fixture/infra.log"
: >"$FIXTURE_MANAGER_LOG"

# Cold preparation must fetch the exact TSV SHA and publish a checkout only after validation.
export FIXTURE_GIT_MODE=correct
"$project/.infra/lib/prepare-pinned-local-path-dependencies.sh"
target="$fixture/rs-json"
[[ -d "$target/.git" ]]
rg -q "fetch .*${FIXTURE_EXPECTED_SHA}" "$FIXTURE_GIT_LOG"
"$project/.infra/lib/prepare-pinned-local-path-dependencies.sh" --check-locked

# Each rejected warm checkout must stop, and shared bootstrap must stop before Cargo.
for mode in wrong-sha wrong-origin dirty; do
    export FIXTURE_GIT_MODE=$mode
    if "$project/.infra/lib/prepare-pinned-local-path-dependencies.sh" >"$fixture/$mode.out" 2>&1; then
        echo "error: fixture unexpectedly accepted $mode checkout" >&2
        exit 1
    fi
    case "$mode" in
        wrong-sha) rg -q 'SHA mismatch' "$fixture/$mode.out" ;;
        wrong-origin) rg -q 'origin mismatch' "$fixture/$mode.out" ;;
        dirty) rg -q 'checkout is dirty' "$fixture/$mode.out" ;;
    esac
done
export FIXTURE_GIT_MODE=wrong-sha
if "$project/.infra/bootstrap.sh" .infra/bin/ci-check.sh >"$fixture/bootstrap.out" 2>&1; then
    echo "error: fixture bootstrap unexpectedly accepted wrong SHA" >&2
    exit 1
fi
[[ ! -e "$FIXTURE_CARGO_LOG" ]]
rg -q 'SHA mismatch' "$fixture/bootstrap.out"
for entrypoint in .infra/bin/coverage.sh .infra/bin/align-ci.sh \
    .infra/bin/dependency-update.sh .infra/bin/style-check.sh \
    .infra/bin/update-dependencies-by-prefix.sh .infra/bin/project-ci-check.sh; do
    helper_count_before=$(rg -c '^SOURCE_HELPER$' "$FIXTURE_ORDER_LOG" || true)
    manager_count_before=$(wc -l <"$FIXTURE_MANAGER_LOG" 2>/dev/null || true)
    if "$project/.infra/bootstrap.sh" "$entrypoint" >"$fixture/required.out" 2>&1; then
        echo "error: fixture unexpectedly accepted wrong SHA for $entrypoint" >&2
        exit 1
    fi
    rg -q 'SHA mismatch' "$fixture/required.out"
    helper_count_after=$(rg -c '^SOURCE_HELPER$' "$FIXTURE_ORDER_LOG" || true)
    manager_count_after=$(wc -l <"$FIXTURE_MANAGER_LOG" 2>/dev/null || true)
    [[ "$helper_count_before" == "$helper_count_after" && "$manager_count_before" == "$manager_count_after" ]]
    [[ ! -e "$FIXTURE_CARGO_LOG" ]]
done
if "$project/.infra/bootstrap.sh" .infra/bin/prepare-local-path-dependencies.sh --check-locked >"$fixture/prepare.out" 2>&1; then
    echo "error: fixture unexpectedly accepted wrong SHA for prepare entrypoint" >&2
    exit 1
fi
rg -q 'SHA mismatch' "$fixture/prepare.out"
[[ ! -e "$FIXTURE_CARGO_LOG" ]]

# Every existing prepare_dependencies caller continues into its helper/tool after pin validation.
assert_preflight_before_helper_and_tool() {
    local entrypoint=$1; shift
    local before git_line helper_line tool_line
    before=$(wc -l <"$FIXTURE_ORDER_LOG")
    export FIXTURE_GIT_MODE=correct
    "$project/.infra/bootstrap.sh" "$entrypoint" "$@"
    git_line=$(awk -v min="$((before + 1))" 'NR >= min && $0 ~ /^GIT status --porcelain/ { line=NR } END { print line }' "$FIXTURE_ORDER_LOG")
    helper_line=$(awk -v min="$((before + 1))" 'NR >= min && $0 == "SOURCE_HELPER" { line=NR } END { print line }' "$FIXTURE_ORDER_LOG")
    tool_line=$(awk -v min="$((before + 1))" 'NR >= min && $0 == "TOOL" { print NR; exit }' "$FIXTURE_ORDER_LOG")
    if [[ -z "$git_line" || -z "$helper_line" || -z "$tool_line" ]]; then
        echo "error: missing ordered pin/helper/tool evidence for $entrypoint (pin=$git_line helper=$helper_line tool=$tool_line after=$before)" >&2
        cat "$FIXTURE_ORDER_LOG" >&2
        cat "$FIXTURE_MANAGER_LOG" >&2
        return 1
    fi
    [[ "$git_line" -lt "$helper_line" && "$helper_line" -lt "$tool_line" ]]
}
assert_preflight_before_helper_and_tool .infra/bin/align-ci.sh
assert_preflight_before_helper_and_tool .infra/bin/ci-check.sh
assert_preflight_before_helper_and_tool .infra/bin/coverage.sh
assert_preflight_before_helper_and_tool .infra/bin/dependency-update.sh --check
assert_preflight_before_helper_and_tool .infra/bin/style-check.sh
assert_preflight_before_helper_and_tool .infra/bin/update-dependencies-by-prefix.sh --dry-run

# The shared verify task invokes this script directly; it must validate before Cargo too.
export FIXTURE_GIT_MODE=correct
if "$project/.infra/check-fuzz-lock.sh" >"$fixture/fuzz-check.out" 2>&1; then
    echo "error: Cargo spy unexpectedly produced a valid fuzz metadata response" >&2
    exit 1
fi
[[ -e "$FIXTURE_CARGO_LOG" ]]
last_git_line=$(awk '$0 ~ /^GIT status --porcelain/ { line=NR } END { print line }' "$FIXTURE_ORDER_LOG")
cargo_line=$(awk '$0 == "CARGO" { print NR; exit }' "$FIXTURE_ORDER_LOG")
[[ -n "$last_git_line" && -n "$cargo_line" && "$last_git_line" -lt "$cargo_line" ]]

# An infrastructure-only action without a dependency-preparation call bypasses the pin.
export FIXTURE_GIT_MODE=wrong-sha
git_count_before_infra=$(wc -l <"$FIXTURE_GIT_LOG")
"$project/.infra/bootstrap.sh" .infra/bin/infra-tool.sh
[[ -e "$FIXTURE_INFRA_LOG" ]]
[[ "$(wc -l <"$FIXTURE_GIT_LOG")" == "$git_count_before_infra" ]]

# Direct project hook must validate first, then reach its Cargo-backed project check.
cat >"$project/.infra/project-ci-check.local.sh" <<'HOOK'
#!/usr/bin/env bash
cargo metadata --locked --format-version 1
HOOK
chmod +x "$project/.infra/project-ci-check.local.sh"
export FIXTURE_GIT_MODE=correct
order_before=$(wc -l <"$FIXTURE_ORDER_LOG")
if "$project/.infra/bootstrap.sh" .infra/bin/project-ci-check.sh >"$fixture/hook.out" 2>&1; then
    echo "error: Cargo spy unexpectedly returned valid project hook metadata" >&2
    exit 1
fi
last_git_line=$(awk -v min="$((order_before + 1))" 'NR >= min && $0 ~ /^GIT status --porcelain/ { line=NR } END { print line }' "$FIXTURE_ORDER_LOG")
cargo_line=$(awk -v min="$((order_before + 1))" 'NR >= min && $0 == "CARGO" { print NR; exit }' "$FIXTURE_ORDER_LOG")
[[ "$last_git_line" -gt "$order_before" && "$last_git_line" -lt "$cargo_line" ]]
echo "pinned-source fixtures passed: existing prep routes validate first; direct hook validates before Cargo; infra-tool bypasses pin"
