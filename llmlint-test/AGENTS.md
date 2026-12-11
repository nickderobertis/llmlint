# llmlint-test/AGENTS.md — the llmlint-test, llmlint-test-e2e, llmlint-test-live and llmlint-test-packaging projects

The rule-testing package (lib `llmlint_test`, bin `llmlint-test`). It is its
**own Cargo workspace** with its own `Cargo.lock`, excluded from the root one, so
nothing it depends on can reach the published llmlint crate or wheel
(release-targets proves that from llmlint's side, reading only this
directory's release manifests).

## Releasing

Released on its own: `release-plz.toml` here (its own tag `llmlint-test-v*`,
changelog, release-PR prefix `llmlint-test-release-` and title, never the
repository's latest), `.github/workflows/release-llmlint-test.yml` (archives,
crate, wheel; `release.yml` skips its tags), `release/package.sh` (the native
archive + wheel), `install.sh` (newest `llmlint-test-v*` archive) and
`pyproject.toml` (`llmlint-test-cli`, depending on `llmlint-cli>=` the floor
`llmlint.rs`'s `MIN_LLMLINT` states; a unit test holds them equal, so raise
both together, to a released llmlint where possible). The release paths are
held by `.github/tests/release.rs`; a new workspace member needs `publish =
false` and a `release = false` entry here.

- Every cargo command here names the manifest (`--manifest-path
  llmlint-test/Cargo.toml`): run from the repository root, cargo otherwise
  resolves the root workspace. Add a dependency with `--manifest-path` too, so
  it lands in this lockfile.
- `tests/e2e` drives the built `llmlint-test` binary (and may drive the built
  llmlint and mock harness, whose builds its `test` depends on); `tests/live` is
  the paid tier: its `live` target is reached by no gate tier, and fails, naming
  the variable, without a credential. Its `test` stays offline.
- `tests/packaging` is the native packaging journey (`packaging` target, `just
  test-packaging`, CI's macOS lane when affected): package.sh's archive and
  wheel installed into clean environments and run on one registered case
  through the real llmlint and oneharness; only `claude` (its `claude` script,
  a schema-instance answerer) is stood in. It builds this tree's llmlint wheel
  as the llmlint-cli it installs (relabelled the floor while the tree is below
  it) and downloads oneharness-cli, so it needs maturin and the network. Its
  scratch must not sit under a directory holding an `llmlint.yml` (llmlint
  discovers configs upward).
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
  `CaseFile`; regenerate with `LLMLINT_UPDATE_SCHEMA=1 cargo test
  --manifest-path llmlint-test/Cargo.toml -p llmlint-test --lib
  committed_schemas`. A case-file change that old files cannot read bumps
  `schema_version`.
- **llmlint support is detected by capability, never by version**
  (`llmlint.rs`): a workspace-built llmlint passes before its release. What
  llmlint reports is read into closed types and refused when malformed; a
  lint report counts only when llmlint's exit code is the one it calls for.
- **oneharness's report is reconciled with the real binary**: `judge.rs`'s
  `real_oneharness` tests run the released oneharness pinned in
  `oneharness-version` (installed under `.dev/` by `just bootstrap`; no
  network in the test) with the judge's own arguments, its provider replaced
  by oneharness's model-free `--mock-harness`, for a structured answer and an
  error response. Bump the pin to move the contract; a missing install fails
  the test, naming `just bootstrap`.
- **llmlint's surface is read, not restated**: config file names come from
  `config --sources`'s `config_names`; `settings.rs`'s `VALUE_FLAGS` and
  `REFUSED_FLAGS` are held to the built llmlint's `lint --help` by a journey,
  so a new `llmlint lint` option taking a value goes in one of them.

## Journeys (`tests/e2e/journeys/`)

Real git repositories built with the git CLI, the built `llmlint-test` driving
the built llmlint and the mock harness. The mock's `LLMLINT_MOCK_TREELOG`
records the tree each judge call could read (placement), `PROMPTLOG` the diff
llmlint judged, `RUNLOG` every judge call (llmlint's rules vs. llmlint-test's
own `e1..` rationale judge). SDK/CLI parity is not a suite of its own: `Sandbox::json`/`json_in` run every journey's
`register`, `check` and `run` through the typed SDK request first, put back
what it left in the sandbox, then run the binary and assert the same exit
code, JSON (timings aside) and repository changes. Use them, not `cmd`, for
any of those three commands with a JSON result. The coverage target builds llmlint-test in
its own target dir and finds llmlint and the mock in `target/debug` through
`LLMLINT_E2E_BIN_DIR`.

## Budget (`budgets.yaml`)

`llmlint-test-check-seconds` times `check` over `budgets/check-suite/` (ten
of llmlint's own commits, registered with `llmlint-test register`) through
`budgets/measure-check.sh` and the `llmlint-test-budgets` measurer. It needs
the full history: a shallow clone fails it, naming the refused cases. Add a
case only at a commit on `main` (squash merges keep them).
