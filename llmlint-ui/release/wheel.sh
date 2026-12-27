#!/usr/bin/env bash
# Build this machine's llmlint-ui-cli wheel into OUT, page and all, from a checkout:
#
#   bash llmlint-ui/release/wheel.sh OUT [maturin build options]
#
# release.yml's Mac job runs it, and the packaging journeys. The page is built unless
# page/dist holds one (a job that was given the page brings it there). Needs maturin at
# the range pyproject.toml's build-system names.
set -euo pipefail

fail() {
  echo "ui-wheel: $1" >&2
  exit 1
}
[ "$#" -ge 1 ] || fail "usage: bash llmlint-ui/release/wheel.sh OUT [maturin build options]"
case "$1" in -*) fail "OUT cannot begin with '-'; give ./$1" ;; esac
mkdir -p "$1"
out="$(cd "$1" && pwd)"
shift
command -v maturin >/dev/null || fail "maturin is not on PATH; install it (pip install 'maturin>=1.7,<2.0'), then rerun"

if [ ! -f llmlint-ui/page/dist/index.html ]; then
  just workspace-tools
  bash scripts/nx run ui-explorer:build
fi
stage="$(mktemp -d "${TMPDIR:-/tmp}/llmlint-ui-wheel.XXXXXX")" || fail "mktemp failed; check that TMPDIR is writable"
trap 'rm -rf "$stage"' EXIT
node llmlint-ui/release/stage.mjs wheel --out "$stage/llmlint-ui"
target="${CARGO_TARGET_DIR:-$PWD/target}"
(cd "$stage/llmlint-ui" && CARGO_TARGET_DIR="$target" maturin build --release --out "$out" "$@")
