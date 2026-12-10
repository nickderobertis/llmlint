# llmlint-test/AGENTS.md — the llmlint-test, llmlint-test-e2e and llmlint-test-live projects

The rule-testing package (lib `llmlint_test`, bin `llmlint-test`; only
`--version` exists yet). It is its **own Cargo workspace** with its own
`Cargo.lock`, excluded from the root one, so nothing it depends on can reach the
published llmlint crate or wheel (release-targets proves that from llmlint's
side, without reading this directory).

- Every cargo command here names the manifest (`--manifest-path
  llmlint-test/Cargo.toml`): run from the repository root, cargo otherwise
  resolves the root workspace. Add a dependency with `--manifest-path` too, so
  it lands in this lockfile.
- `tests/e2e` drives the built `llmlint-test` binary (and may drive the built
  llmlint and mock harness, whose builds its `test` depends on); `tests/live` is
  the paid tier: its `live` target is reached by no gate tier, and fails, naming
  the variable, without a credential. Its `test` stays offline.
- `budgets` checks `budgets.yaml` here when one exists; no file, or an empty
  budget list, passes.
- Not released: `release-plz.toml` here lists every package with
  `release = false`.
- Coverage: `llmlint-test-e2e:coverage` holds `llmlint-test/src` to 95% lines
  from the unit tests and the journeys, apart from the root union (its profiles
  live in `target/llmlint-test-cov`); `LLMLINT_COVERAGE=off` skips it.
