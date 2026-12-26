#!/usr/bin/env bash
# The `llmlint-test-judge-calls-per-case` budget's command
# (llmlint-test/budgets.yaml): build its reader and report the figure from the
# telemetry `llmlint-test-e2e:test` recorded.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)" || {
  echo "judge-calls.sh: cannot find the repository it sits in; run it from a clone of llmlint" >&2
  exit 2
}
cd "$root" || {
  echo "judge-calls.sh: cannot enter $root; check its permissions" >&2
  exit 2
}
# Why --ignore-rust-version: measure-check.sh, which shares this build.
exec cargo run --quiet --release --locked --ignore-rust-version \
  --manifest-path llmlint-test/Cargo.toml -p llmlint-test-budgets --bin judge-calls -- \
  llmlint-test/tests/e2e/telemetry/judge-calls.json
