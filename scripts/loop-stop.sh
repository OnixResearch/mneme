#!/usr/bin/env bash
# OMP --until predicate: 0 = complete or explicitly blocked; 1 = work remains;
# >1 = broken loop control. This command never runs builds or test suites.
set -euo pipefail
script_dir="$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
if ! command -v node >/dev/null 2>&1; then
  printf '%s\n' 'Loop control error: node is unavailable; enter nix develop first.' >&2
  exit 2
fi
exec node "$script_dir/loop-state.mjs" stop
