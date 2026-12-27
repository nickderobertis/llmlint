# llmlint-test/AGENTS.md — the llmlint-test, llmlint-test-e2e, llmlint-test-live, llmlint-test-packaging, llmlint-test-history-scale and llmlint-test-sdk* projects

The rule-testing package (lib `llmlint_test`, bin `llmlint-test`). It is its
**own Cargo workspace** with its own `Cargo.lock`, excluded from the root one, so
nothing it depends on can reach the published llmlint crate or wheel
(release-targets proves that from llmlint's side, reading only this
directory's release manifests).

## Releasing

Released on its own, under `llmlint-test-v*` tags that are never the
repository's latest (llmlint's own `install.sh` installs that one). The
`llmlint-cli` floor in `pyproject.toml` is the first llmlint release with what
llmlint-test reads from it: raise it, with `MIN_LLMLINT`, only when
llmlint-test starts reading something newer, and to a released llmlint where
possible. A new workspace member needs `publish = false` and a `release =
false` entry in `release-plz.toml` here.

- Every cargo command here names the manifest (`--manifest-path
  llmlint-test/Cargo.toml`): run from the repository root, cargo otherwise
  resolves the root workspace. Add a dependency with `--manifest-path` too, so
  it lands in this lockfile.
- `tests/e2e` drives the built `llmlint-test` binary (and may drive the built
  llmlint and mock harness, whose builds its `test` depends on); `tests/live` is
  the paid tier: its `live` target is reached by no gate tier, and fails, naming
  the variable, without a credential. Its `test` stays offline.
- `tests/discovery-plugin` is the test plugin and the README's worked example, with an
  `AGENTS.md` of its own; `journeys/discovery_plugins.rs` drives it.
- `tests/packaging` (the `packaging` target, CI's macOS lane when affected)
  needs maturin and the network. Its scratch must not sit under a directory
  holding an `llmlint.yml`: llmlint discovers configs upward.
- Coverage: `llmlint-test-e2e:coverage` holds `llmlint-test/src` to 95% lines
  from the unit tests and the journeys, apart from the root union (its profiles
  live in `target/llmlint-test-cov`); `LLMLINT_COVERAGE=off` skips it.

## Constraints the code holds

- **Git and code hosts only through onevcs.** How git and a host behave (a
  repository's root, what git ignores, a shallow clone's remedy, how a pull
  request's history is stored and fetched) is onevcs's `history` module's to
  answer. No source starts git, names a git command, the `.git` directory or a
  ref path, or matches gitignore patterns; git2/gix come only through
  onevcs, and the `ignore` crate only inside llmlint's (all unit-tested in `process.rs`,
  the one place the package starts a process itself). Following symlinks and opening directories
  (`worktree.rs`) is file-system work and stays here. The suites build their
  fixtures with the git CLI, so a journey can catch a fault in onevcs.
- **A case names a pull request by number**, never by a ref: where a host keeps
  it is onevcs's knowledge, and no message, schema or document spells it.
- **The SDK is the CLI.** `cli.rs` parses into `lib.rs`'s `Request`; a unit
  test holds every CLI option to a `Request` field by name. `--format` alone is
  CLI-only (rendering). Add an option to both or neither.
- **Committed schemas** (`schemas/`) are generated from `Settings` and
  `CaseFile`; regenerate with `LLMLINT_UPDATE_SCHEMA=1 cargo test
  --manifest-path llmlint-test/Cargo.toml -p llmlint-test --lib
  committed_schemas`. A case-file change that old files cannot read bumps
  `schema_version`.
- **Documents** (`src/documents.rs`; its head states what holds for all of
  them) are the shapes suite runs, cases and examples are written in, with their
  goldens in `schemas/documents/`: after a change, regenerate those (`…
  documents::tests::committed_schemas`), then both SDKs (below), and bring the examples in
  `tests/fixtures/history_documents/` along. A shape both tools use is llmlint's,
  taken from its **released** crate (`llmlint` in `Cargo.toml`, an exact version and
  never a path), so it changes there first and arrives by moving that version;
  `tests/e2e/journeys/schema.rs` holds the built llmlint to it. A whole llmlint document is carried unread, its schema only
  named. A new document's name also goes in
  `tests/release-targets/llmlint-test-names.toml`.
- **The SDKs in other languages** (`sdks/`) hold to `../sdks/AGENTS.md`, as llmlint's
  do. What differs: they are generated from `sdks/documents.json`, `llmlint-test
  schema` with llmlint's own documents described inside it by the release in
  `Cargo.toml`, which the schema test above writes with the others (`bun
  llmlint-test/sdks/typescript/scripts/generate.ts`, `bun tools/python/uv.mjs run python
  llmlint-test/sdks/python/generate.py`); and `dir`, `discovery` and the `cases` of
  examples have no flag, so each client spells them, `dir` and `discovery` last among
  `--set`, where they win. A question or a flag added to the command fails
  `tests/sdks` until both SDKs, its `src/main.rs` and a case have it. A case there that
  every asker is refused proves nothing, unless the refusal is the point.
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
- **A commit's change is read once, in `patch.rs`**, from onevcs's diff: a place
  is held to the lines it shows, so an example always points into its own patch.
  A column counts code points, as `@llmlint/ui` marks them.
- **History** (`src/history/`): every list reads through `origin.rs`'s `Origin`, which
  knows nothing of files; `store.rs` alone knows the layout, and `lint_runs.rs` alone
  asks llmlint about its records. Nothing here reads a file under `lint/` but to weigh
  it. A suite run shares no file with another, so its disk is its own to count and
  remove. A layout an older llmlint-test would misread raises `FORM`.
- **Discovery plugins**: starting one, its environment, limits, errors, cursors and index
  are `llmlint::discovery`'s. Here is only what a suite run is
  (`discovered.rs`), the answers over all of them (`everywhere.rs`) and what the
  user-level file took out (`registered.rs`). What the module lacks is added to llmlint
  and released, never copied. What a plugin says is data: it opens no path, starts no
  program and reaches no llmlint. No message repeats what an entry holds but its name.
- **Interrupting llmlint-test while a plugin hangs can leave that plugin running** on
  Linux and macOS: the module starts it in a process group of its own, and what ends it
  with its caller is not public in `llmlint::discovery` yet.
- **A suite run is removed in three steps**: its record moves to `removing/`, llmlint
  removes its lint runs, the record goes. Keep that order: stopped anywhere, what is
  left still has the ids to finish by.
- **A case is judged in a snapshot with no `origin`**, so its lint run names a throwaway
  directory. What stands in its place comes from `rules --all` in the real checkout, by
  the rule's name, which is one rule's in a config.
- **llmlint's surface is read, not restated**: config file names come from
  `config --sources`'s `config_names`; `settings.rs`'s `VALUE_FLAGS`,
  `REFUSED_FLAGS` and `HISTORY_FLAGS` are held to the built llmlint's `lint --help` by a journey,
  so a new `llmlint lint` option taking a value goes in one of them.

## Journeys (`tests/e2e/journeys/`)

Real git repositories built with the git CLI, the built `llmlint-test` driving
the built llmlint and the mock harness. The mock's `LLMLINT_MOCK_TREELOG`
records the tree each judge call could read (placement), `PROMPTLOG` the diff
llmlint judged, `RUNLOG` every judge call (llmlint's rules vs. llmlint-test's
own `e1..` judge). SDK/CLI parity is not a suite of its own: `Sandbox::json`/`json_in` run every journey's
`register`, `check`, `run` and `examples` through the typed SDK request first, put back
what it left in the sandbox (refs included), then run the binary and assert the same exit
code, JSON (timings aside) and repository changes. Use them, not `cmd`, for
any of those four commands with a JSON result. The history journeys
(`history*.rs`) use `ask`, which holds each answer to its schema, and call `History`
themselves where they claim parity. The coverage target builds llmlint-test in
its own target dir and finds llmlint and the mock in `target/debug` through
`LLMLINT_E2E_BIN_DIR`.

## Budgets (`budgets.yaml`)

`llmlint-test-check-seconds` times `check` over `budgets/check-suite/` (ten
of llmlint's own commits, registered with `llmlint-test register`) through
`budgets/measure-check.sh` and the `llmlint-test-budgets` measurer. It needs
the full history: a shallow clone fails it, naming the refused cases. Add a
case only at a commit on `main` (squash merges keep them).

`llmlint-test-judge-calls-per-case` is read from `tests/e2e/telemetry/`, which
only the `test` target has the workload journey in `expectations.rs` record
(`JUDGE_CALLS_TELEMETRY`), so a coverage run beside it writes nothing. Everything
a rationale must decide for a case goes in its one judge call: a new kind of
expectation joins it.
