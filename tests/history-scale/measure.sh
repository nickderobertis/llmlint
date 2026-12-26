#!/usr/bin/env bash
# This project's `test` target after its unit tests: build the optimized llmlint a
# person runs, and record what its history costs in telemetry/history.json. The
# build has a target directory of its own, so that no other build's artifacts are
# replaced, and skips the release profile's link-time optimization, which costs
# more time here than it saves the questions.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.." || {
  echo "measure.sh: cannot enter the repository root; run it from an intact checkout" >&2
  exit 1
}
export CARGO_TARGET_DIR=target/history-scale
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo build --release --locked --quiet \
  -p llmlint -p llmlint-mock-oneharness -p llmlint-history-scale || {
  echo "measure.sh: the optimized build into $CARGO_TARGET_DIR failed (above); fix it, or free disk space, then rerun" >&2
  exit 1
}
built="$CARGO_TARGET_DIR/release"
exec "$built/llmlint-history-scale" measure \
  "$built/llmlint" "$built/llmlint-mock-oneharness" \
  tests/history-scale/telemetry/history.json
