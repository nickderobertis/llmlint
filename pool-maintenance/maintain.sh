#!/usr/bin/env bash
# This repository's declared pool maintenance: the command onevcs.toml names,
# which onevcs runs in each idle warm-pool slot's worktree (and `just
# pool-maintenance` runs by hand). It removes, from every target dir pins.sh
# names, each unit's superseded builds older than 2 days, keeping each unit's
# newest build and every build from the last 2 days.
#
# Exit status: the pruner's; 1 when pins.sh cannot be read or names no target
# dir, or the pruner is not on PATH.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)" \
  || {
    echo "pool-maintenance: cannot resolve its own directory from ${BASH_SOURCE[0]}; run it from an intact checkout." >&2
    exit 1
  }
# bash 3.2 (macOS) exits under set -e at a failed `.` before any `||` runs, so the
# file is tested readable first.
unreadable_pins() {
  echo "pool-maintenance: cannot read $HERE/pins.sh, which names the target dirs to prune; restore it from git (git checkout -- pool-maintenance/pins.sh)." >&2
  exit 1
}
[ -r "$HERE/pins.sh" ] || unreadable_pins
# shellcheck source=pool-maintenance/pins.sh
. "$HERE/pins.sh" || unreadable_pins
cd "$HERE/.." || {
  echo "pool-maintenance: cannot enter the repository root $HERE/..; run it from an intact checkout." >&2
  exit 1
}

command -v cargo-prune-superseded >/dev/null \
  || {
    echo "pool-maintenance: cargo-prune-superseded not found on PATH; run just bootstrap" >&2
    exit 1
  }
read -r -a targets <<<"${POOL_MAINTENANCE_TARGETS:-}"
[ "${#targets[@]}" -gt 0 ] || {
  echo "pool-maintenance: $HERE/pins.sh's POOL_MAINTENANCE_TARGETS names no target dir to prune; restore it from git (git checkout -- pool-maintenance/pins.sh)." >&2
  exit 1
}
exec cargo-prune-superseded --keep-within 2d "${targets[@]}"
