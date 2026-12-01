#!/usr/bin/env bash
set -euo pipefail

project_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)

mode=update
show_help=false
invalid_option=false
for arg in "$@"; do
    case "$arg" in
        --check) mode=check ;;
        --update) mode=update ;;
        -h|--help) show_help=true ;;
        *) invalid_option=true ;;
    esac
done

bootstrap_status=0
if "$project_root/.infra/bootstrap.sh" .infra/bin/dependency-update.sh "$@"; then
    :
else
    bootstrap_status=$?
fi

if [[ "$show_help" == true ]]; then
    exit "$bootstrap_status"
fi

if [[ "$invalid_option" == true ]]; then
    exit "$bootstrap_status"
fi

if [[ "$mode" == update ]]; then
    enforcement_status=0
    if bash "$project_root/.infra/bin/dependency-time-floor.sh" --enforce; then
        :
    else
        enforcement_status=$?
    fi
    if (( bootstrap_status != 0 )); then
        exit "$bootstrap_status"
    fi
    exit "$enforcement_status"
fi

if (( bootstrap_status != 0 )); then
    exit "$bootstrap_status"
fi
exec bash "$project_root/.infra/bin/dependency-time-floor.sh" --check
