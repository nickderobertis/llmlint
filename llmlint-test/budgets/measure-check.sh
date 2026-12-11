#!/usr/bin/env bash
# The `llmlint-test-check-seconds` budget's command (llmlint-test/budgets.yaml):
# build the release llmlint-test and its measurer, plus the workspace llmlint
# and mock harness it reads today's configs through, then time `llmlint-test
# check` over the check suite in this clone. The measurer reports the seconds
# to onebudgetspec, and fails loudly when the clone lacks the suite's history.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
cargo build --quiet --release --locked --manifest-path llmlint-test/Cargo.toml \
  -p llmlint-test --bin llmlint-test
# onebudgetspec-core declares rust-version 1.97 yet compiles on the pinned
# 1.96.0; drop --ignore-rust-version when rust-toolchain.toml reaches 1.97.
cargo build --quiet --release --locked --ignore-rust-version \
  --manifest-path llmlint-test/Cargo.toml -p llmlint-test-budgets
cargo build --quiet --locked -p llmlint --bin llmlint -p llmlint-mock-oneharness
target="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
if [[ -z "$target" ]]; then
  echo "measure-check.sh: cargo metadata reported no target_directory; run it by hand to see why" >&2
  exit 2
fi

# No llmlint, oneharness or git variable steers the run but the ones set here.
while IFS= read -r name; do unset "$name"; done < <(compgen -e | grep -E '^(LLMLINT_|ONEHARNESS_|GIT_)' || true)
export LLMLINT_TEST_LLMLINT__BIN="$target/debug/llmlint"
export LLMLINT_ONEHARNESS_BIN="$target/debug/llmlint-mock-oneharness"
exec "$target/release/measure-check" "$target/release/llmlint-test" check \
  --config llmlint-test/budgets/check-suite/llmlint-test.yaml --format json
