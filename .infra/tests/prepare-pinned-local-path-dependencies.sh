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
printf '../rs-json\thttps://github.com/qubit-ltd/rs-json\t39d8be36db5ca730fa0135b9de57ae1fd710886f\n' \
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
exit 92
MOCK_CARGO
chmod +x "$mock_bin/git" "$mock_bin/cargo"

export PATH="$mock_bin:$PATH"
export FIXTURE_EXPECTED_SHA=39d8be36db5ca730fa0135b9de57ae1fd710886f
export FIXTURE_GIT_LOG="$fixture/git.log"
export FIXTURE_CARGO_LOG="$fixture/cargo.log"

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
echo "pinned-source fixtures passed: cold exact SHA, correct warm, wrong SHA/origin, dirty, pre-Cargo rejection"
