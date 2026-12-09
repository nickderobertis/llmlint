#!/usr/bin/env bash
# The real-oneharness suite (the project's `network` target): install the
# released oneharness at each justfile pin (install-oneharness.sh prints its
# path) — the multi-file floor and the release whose config report the mock
# reproduces — then run the #[ignore]-d tests against them. Needs PyPI the
# first time.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.." || {
  echo "network.sh: cannot enter the repository root; run it from an intact checkout whose directories you can read and enter." >&2
  exit 1
}
bin="$(bash tests/real-oneharness/install-oneharness.sh)"
report_bin="$(bash tests/real-oneharness/install-oneharness.sh oneharness-cli-report-version)"
LLMLINT_REAL_ONEHARNESS="$bin" LLMLINT_REAL_ONEHARNESS_REPORT="$report_bin" exec cargo nextest run -p llmlint-real-oneharness --locked --run-ignored only
