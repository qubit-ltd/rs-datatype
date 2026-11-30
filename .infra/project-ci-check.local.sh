#!/usr/bin/env bash
set -euo pipefail

project_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
exec bash "$project_root/.infra/bin/dependency-time-floor.sh" --check
