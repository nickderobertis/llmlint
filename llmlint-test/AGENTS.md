# llmlint-test/AGENTS.md — the llmlint-test, llmlint-test-e2e and llmlint-test-live projects

The rule-testing package (lib `llmlint_test`, bin `llmlint-test`). It is its
**own Cargo workspace** with its own `Cargo.lock`, excluded from the root one, so
nothing it depends on can reach the published llmlint crate or wheel
(release-targets proves that from llmlint's side, without reading this
directory).

- Every cargo command here names the manifest (`--manifest-path
  llmlint-test/Cargo.toml`): run from the repository root, cargo otherwise
  resolves the root workspace. Add a dependency with `--manifest-path` too, so
  it lands in this lockfile.
- `tests/e2e` drives the built `llmlint-test` binary (and may drive the built
  llmlint and mock harness, whose builds its `test` depends on); `tests/live` is
  the paid tier: its `live` target is reached by no gate tier, and fails, naming
  the variable, without a credential. Its `test` stays offline.
- Coverage: `llmlint-test-e2e:coverage` holds `llmlint-test/src` to 95% lines
  from the unit tests and the journeys, apart from the root union (its profiles
  live in `target/llmlint-test-cov`); `LLMLINT_COVERAGE=off` skips it.

## Constraints the code holds

- **Git only through onevcs.** `src/process.rs` is the one place a process
  starts (llmlint, oneharness); no source names git as a program, and git2/gix
  are reached only through onevcs (both unit-tested in `process.rs`).
- **The SDK is the CLI.** `cli.rs` parses into `lib.rs`'s `Request`; a unit
  test holds every CLI option to a `Request` field by name. `--format` alone is
  CLI-only (rendering). Add an option to both or neither.
- **Committed schemas** (`schemas/`) are generated from `Settings` and
  `CaseFile`; regenerate with `LLMLINT_TEST_UPDATE_SCHEMA=1 cargo test
  --manifest-path llmlint-test/Cargo.toml -p llmlint-test --lib
  committed_schemas`. A case-file change that old files cannot read bumps
  `schema_version`.
- **llmlint support is detected by capability, never by version**
  (`llmlint.rs`): a workspace-built llmlint passes before its release.

## Journeys (`tests/e2e/journeys/`)

Real git repositories built with the git CLI, the built `llmlint-test` driving
the built llmlint and the mock harness. The mock's `LLMLINT_MOCK_TREELOG`
records the tree each judge call could read (placement), `PROMPTLOG` the diff
llmlint judged, `RUNLOG` every judge call (llmlint's rules vs. llmlint-test's
own `e1..` rationale judge). `basics` register/run; `diff` the judged diff;
`expectations` result/relevant/rationale and their refusals; `placement`
carrying; `rebase` step-1 refusals; `snapshot` the checkout left untouched;
`commands` exit codes, filters, precedence, schema, too-old llmlint, unknown
rule ignores; `sdk` the SDK's schemas and own entry points. SDK/CLI parity is
not a suite of its own: `Sandbox::json`/`json_in` run every journey's
`register`, `check` and `run` through the typed SDK request first, put back
what it left in the sandbox, then run the binary and assert the same exit
code, JSON (timings aside) and repository changes. Use them, not `cmd`, for
any of those three commands with a JSON result. The coverage target builds llmlint-test in
its own target dir and finds llmlint and the mock in `target/debug` through
`LLMLINT_TEST_E2E_BIN_DIR`.

## Budget (`budgets.yaml`)

`llmlint-test-check-seconds` times `check` over `budgets/check-suite/` (ten
of llmlint's own commits, registered with `llmlint-test register`) through
`budgets/measure-check.sh` and the `llmlint-test-budgets` measurer. It needs
the full history: a shallow clone fails it, naming the refused cases. Add a
case only at a commit on `main` (squash merges keep them).
