#!/usr/bin/env bash
set -euo pipefail

project_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
table="$project_root/.infra/ci/local-path-dependencies.tsv"
check_locked=false
for arg in "$@"; do
    case "$arg" in
        --check-locked) check_locked=true ;;
        *) echo "error: unknown local dependency preparation option '$arg'" >&2; exit 2 ;;
    esac
done
[[ -f "$table" ]] || exit 0

github_repository_path() {
    case "$1" in
        https://github.com/*) printf '%s\n' "${1#https://github.com/}" ;;
        git@github.com:*) printf '%s\n' "${1#git@github.com:}" ;;
        ssh://git@github.com/*) printf '%s\n' "${1#ssh://git@github.com/}" ;;
        *) return 1 ;;
    esac | sed 's/\.git$//'
}

verify_checkout() {
    local path=$1 origin=$2 revision=$3 actual_root actual_origin actual_revision dirty
    [[ -d "$path" && ( -d "$path/.git" || -f "$path/.git" ) ]] || {
        echo "error: pinned local dependency is not a Git checkout: $path" >&2; return 1;
    }
    actual_root=$(git -C "$path" rev-parse --show-toplevel 2>/dev/null) || {
        echo "error: cannot resolve local dependency Git root: $path" >&2; return 1;
    }
    actual_root=$(cd "$actual_root" && pwd -P)
    path=$(cd "$path" && pwd -P)
    [[ "$actual_root" == "$path" ]] || {
        echo "error: local dependency is not a checkout root: $path" >&2; return 1;
    }
    actual_origin=$(git -C "$path" remote get-url origin 2>/dev/null) || {
        echo "error: cannot read local dependency origin: $path" >&2; return 1;
    }
    [[ "$(github_repository_path "$actual_origin")" == "$(github_repository_path "$origin")" ]] || {
        echo "error: local dependency origin mismatch at $path: expected $origin, got $actual_origin" >&2; return 1;
    }
    actual_revision=$(git -C "$path" rev-parse HEAD 2>/dev/null) || return 1
    [[ "$actual_revision" == "$revision" ]] || {
        echo "error: local dependency SHA mismatch at $path: expected $revision, got $actual_revision" >&2; return 1;
    }
    dirty=$(git -C "$path" status --porcelain --untracked-files=all 2>/dev/null) || return 1
    [[ -z "$dirty" ]] || {
        echo "error: local dependency checkout is dirty at $path ($revision):" >&2
        printf '%s\n' "$dirty" >&2
        return 1
    }
}

while IFS=$'\t' read -r relative_path repository_url revision; do
    relative_path=${relative_path%$'\r'}
    repository_url=${repository_url%$'\r'}
    revision=${revision%$'\r'}
    [[ -z "$relative_path" || "$relative_path" == \#* ]] && continue
    [[ "$relative_path" == ../* && "$relative_path" != *$'\t'* && -n "$repository_url" && "$revision" =~ ^[0-9a-f]{40}$ ]] || {
        echo "error: invalid pinned local dependency entry in $table: $relative_path" >&2; exit 2;
    }
    target="$project_root/$relative_path"
    if [[ -e "$target" || -L "$target" ]]; then
        verify_checkout "$target" "$repository_url" "$revision"
        continue
    fi
    if [[ "$check_locked" == true ]]; then
        echo "error: pinned local dependency is missing at $target (expected $revision)" >&2
        exit 1
    fi
    parent=$(dirname "$target")
    mkdir -p "$parent"
    temporary=$(mktemp -d "$parent/.$(basename "$target").prepare.XXXXXX")
    trap 'rm -rf -- "$temporary"' EXIT
    if ! git -C "$temporary" init -q; then exit 1; fi
    git -C "$temporary" remote add origin "$repository_url"
    git -C "$temporary" fetch --quiet origin "$revision"
    git -C "$temporary" checkout --quiet --detach FETCH_HEAD
    verify_checkout "$temporary" "$repository_url" "$revision"
    # Publish only if the expected sibling is still absent. Never replace a checkout.
    if [[ -e "$target" || -L "$target" ]]; then
        echo "error: local dependency appeared during preparation; preserving it: $target" >&2
        exit 1
    fi
    mv -T -- "$temporary" "$target"
    trap - EXIT
done < "$table"
