# AGENTS.md

Durable instructions for humans and agents in this repo. Write for a future
maintainer, not as a session log. Put deterministic steps in scripts; keep this
file for constraints, tradeoffs, and judgment.

> `CLAUDE.md` is a symlink to this file (`ln -s AGENTS.md CLAUDE.md`). Edit
> `AGENTS.md` only; the two must never drift.

## What this repo is

`llmlint` is a Rust CLI that uses an **LLM as a judge** to enforce code-quality
checks deterministic linters can't express — architectural-pattern adherence,
coding-style intent, org-objective alignment. It is **additive** to deterministic
linters (use those wherever a check *can* be deterministic), never a replacement.
A YAML config declares rules, agents, file globs, and a prompt template; llmlint
drives real coding harnesses **through `oneharness`** and reads its validated
structured output. Consumers: developers and CI gating a repo's quality.

## Two standing goals on every task

The user drives product features and their request is the priority — but carry
two goals into *every* task. When either is the lowest-error path to what the
user asked, fold it into the same task without asking first; surface the rest as
follow-ups (see "After the main task").

1. **Engineer the context for next time.** Make the next agent (and you) see
   more for less: realistic end-to-end tests that drive the real binary the way a
   user does (the e2e suite against the mock-oneharness fixture) — especially when
   a reported bug slipped past the existing ones — scripts and `just` recipes that
   automate repetitive steps and shrink their output to signal, and terse
   `AGENTS.md` notes capturing what the code doesn't make obvious.
2. **Engineer the codebase and environment.** Be the engineer the user isn't:
   prioritize the technical initiatives that keep the codebase clean,
   maintainable, and repeatable, and keep environment setup automated and
   consistent (`just setup` on a bare machine, `just bootstrap` in CI). The strict
   `just check` gate plus local/CI parity (same recipes, the toolchain pinned in
   `rust-toolchain.toml`) make results repeatable — not "works on my machine." A
   clean base and a reproducible environment are usually how the user's feature
   ships with a low error rate.

## Stack and composition

- References composed: base.md, project-graph.md, shapes/cli.md,
  shapes/react.md, languages/rust.md, languages/bash.md, languages/typescript.md,
  languages/python.md, intersections/rust-cli.md, ci.md, releasing.md, llmlint.md (`llmlint.yml` pins
  each one's rule fragment).

Bash is a composed language because the scripts carry real logic (target shell,
toolchain and coverage floor under "Shell"). TypeScript is one because each tool
ships its documents as an npm package of generated types (`sdks/typescript`,
`llmlint-test/sdks/typescript`): one bun workspace and root `bun.lock`, Biome
(`biome.json`) to format and lint, `tsc` (`tsconfig.base.json`, `strict`) as the
`typecheck` target, and `bun test`, with the 95% line floor in the `bunfig.toml`
of each project that has lines to run. Python is one because `llmlint-sdk` and
`llmlint-test-sdk` ship (`sdks/python`, `llmlint-test/sdks/python`): one uv workspace, declared in the root `pyproject.toml` with the one
`uv.lock`, the uv `.tool-versions` pins (always through `tools/python/uv.mjs`), ruff,
`ty` and pytest, with the 95% line floor in each project's `pyproject.toml`. It is
3.12, not the 3.14 `languages/python.md` asks for, because a user's machine runs it.
React is composed for `@llmlint/ui`
(`llmlint-ui/packages/ui`), the component library. Three other languages are
**supporting tooling** only, neither built nor shipped: **PowerShell**
(`tests/win-color/win-console-color.ps1`, which must read back a real Windows
console buffer),
**JavaScript on bun** (Nx itself, from `package.json` + the one `bun.lock`, bun
pinned in `.tool-versions`; the `tools/` checks, the CI routing scripts and their
tests, and the test discovery plugin) and **Ruby** (`tools/coverage/shcov.rb`, driving bashcov from the root
`Gemfile.lock`).

[//]: # "llmlint: ignore-block[agents_md_durable_and_terse] this list is the composition record the create-repo baseline requires Stack and composition to carry: the projects in the graph, each with its boundary tag and the one-line reason it is a project, and the only place tags and ownership read together; each project.json holds a definition, not why the graph is cut this way"
**Projects in the graph** (`nx.json` + a `project.json` per project; the tag is
its boundary type). Each folder's own AGENTS.md holds its conventions.

- `llmlint` (`type:app`, `src/`) — the published crate and its unit tests.
- `config-lint-plugin` (`type:contract`, `assets/`) — the published plugin,
  schema and embedded templates; depends on nothing.
- `llmlint-mock-oneharness` (`type:fixture`, `tests/mock-oneharness/`) — the
  oneharness wire double behind `--oneharness-bin`.
- `discovery-plugin` (`type:fixture`, `tests/discovery-plugin/`) — a discovery
  plugin over made-up documents, for any suite to register, and the README's
  worked example; a script on bun that links nothing of llmlint.
- `llmlint-e2e` (`type:e2e`, `tests/e2e/`) — the binary journeys.
- `llmlint-e2e-released` (`type:e2e`, `tests/e2e/released/`) — history beside an
  older llmlint, oneharness and onevcs as released (`just bootstrap` installs
  them); apart so that no offline journey's edit runs a real tool.
- `history-scale` (`type:bench`, `tests/history-scale/`) — what history costs at a
  real size, its two budgets, and the seeded generator of a large history.
- `fingerprint-version` (`type:e2e`) — builds a second llmlint to prove its
  version is in `llmlint fingerprint`; its own workflow runs it.
- `release-targets`, `release-packaging`, `real-oneharness` (`type:external`) —
  the release declaration (offline `test`, `network`), native packaging, and the
  PyPI-installed oneharness suite.
- `release-plz` (`type:external`, `tests/release-plz/`) — the pinned release-plz
  run over each package's release configuration; its inputs are only the release
  files it reads, so no source or other workflow edit runs it.
- `sdk-typescript` and `sdk-python` (`type:sdk`, `sdks/`), `@llmlint/sdk` and
  `llmlint-sdk`, and `llmlint-test-sdk-typescript` and `llmlint-test-sdk-python`
  (`type:sdk`, `llmlint-test/sdks/`), `@llmlint/test-sdk` and `llmlint-test-sdk` —
  each asks its installed tool, with types generated from that tool's committed
  schemas, an input rather than an edge to its crate. `typescript-tools` and
  `python-tools` (`type:tooling`, `tools/typescript`, `tools/python`) — the
  generators, program runners and conformance core any tool's SDKs are made with.
- `sdks-conformance` (`type:e2e`, `tests/sdks/`) — every SDK, the Rust library
  among them, held to the built program's answers. `sdks-packaging`
  (`type:external`, `tests/sdks-packaging/`) — both as packed and installed.
  `llmlint-test-sdks-conformance` and `llmlint-test-sdks-packaging` (under
  `llmlint-test/tests/`) — the same for llmlint-test's, and the two tools joined by a
  rule's id; apart so that no llmlint-test edit runs llmlint's.
- `llmlint-ui` (`type:app`, `llmlint-ui/`) — the page over both tools' histories and the
  API behind it, a crate another server can mount; its suites are `llmlint-ui-api`
  (`type:e2e`, each route beside both command lines), `llmlint-ui-explorer-e2e` (`type:e2e`,
  the app in a browser and the time its pages take), `llmlint-ui-packaging`
  (`type:external`, its three packages as published) and `llmlint-ui-recorded`
  (`type:fixture`, the machine they ask).
- `ui-explorer` (`type:ui`, `llmlint-ui/apps/explorer`) — the page itself, which llmlint-ui
  waits for and never depends on.
- `ui` (`type:ui`, `llmlint-ui/packages/ui`) — `@llmlint/ui`, React components
  over both tools' documents; it reads the SDKs' types and no crate.
  `ui-fixtures` (`type:fixture`) — made-up histories and a server answering for
  them. `ui-e2e` (`type:e2e`) — its journeys in a real browser and as an
  installed package.
- `npm-tooling` (`type:tooling`, `npm/`) — the npm build, publish, verify and
  recovery scripts, the launcher and the two package templates.
- `npm-packaging` (`type:external`, `tests/npm-packaging/`) — their offline
  journeys against a stand-in registry; `npm-packaging-e2e` (`type:external`,
  `tests/npm-packaging-e2e/`) — real built binaries with the real
  `oneharness-cli` (network). Both read `npm/` as inputs, with no edge to
  either crate, so their source never selects them.
- `live` (`type:live`) — the paid live tier, plus its offline input checks.
- `win-color` (`type:e2e`) — the Windows console rendering check.
- `oneharness-report` (`type:e2e`) — the built `llmlint fingerprint` against
  the newest oneharness release `just bootstrap` installs; apart from
  `real-oneharness` so an installer edit never runs a real binary.
- `screenshots` (`type:capture`), `bench` (`type:bench`) — informational.
- `llmlint-test-discovery-plugin` (`type:fixture`,
  `llmlint-test/tests/discovery-plugin/`) — the same over made-up suite runs, for
  llmlint-test's suites and README.
- `llmlint-test` (`type:app`, `llmlint-test/`), `llmlint-test-e2e` (`type:e2e`),
  `llmlint-test-live` (`type:live`), `llmlint-test-packaging`
  (`type:external`) and `llmlint-test-history-scale` (`type:bench`) — the
  rule-testing package, its binary journeys (which drive the built llmlint and
  mock harness), its paid tier (`live`, reached by no gate tier) with an offline
  `test`, its native packaging journey, and its seeded generator of a large
  history of suite runs.
- `repo-tooling` (`type:tooling`, `scripts/`), `ci-workflows` (`type:tooling`,
  `.github/`), `github-workflows` (`type:tooling`, `.github/tooling/`: the
  routing proofs), `shell-tools` (`type:tooling`, `tools/shell/`).
- `pool-maintenance` (`type:tooling`, the declared worktree-pool maintenance),
  `pool-maintenance-host` and `pool-maintenance-budget` (`type:external`: its
  journey against the real toolchain and pruner, and its host-labelled budget).
- `workspace`, `coverage`, `shell-coverage`, `coverage-driver`
  (`type:workspace`) — the boundary and supply-chain checks, the two coverage
  gates, and their drivers.
[//]: # "llmlint: ignore-end[agents_md_durable_and_terse]"

Every project declares the repo-uniform target names that apply to it (`format`,
`lint`, `lint-workflows`, `typecheck`, `build`, `test`, `doc`, `coverage`,
`budgets`). A target that must never fan out into a gate tier gets a name of its own
(`network`, `packaging`, `version-proof`, `live`, `win-color`, `capture`,
`bench*`, `supply-chain`, …), so `nx run-many -t test` can never reach it. Tags
bound the edges (`tools/project-boundaries.json`, the `workspace` project's
`lint`): the crate, contract, fixture and tooling may never depend on an
expensive project (`e2e`, `external`, `live`, `capture`, `bench`), nor an
expensive project on another.

Deliberate decisions and deviations (so they aren't re-litigated):

- **Nx ownership is narrow.** Nx gives a file to the deepest project root holding
  it, and selects a project for any file a target names as an input. The root
  package's project is rooted at `src/` and every project names exactly what it
  reads, so a repo-root file (the justfile, docs, README) selects only the
  projects that read it — never the crate and its dependents — and a file
  nothing reads selects nothing. Prefer an explicit input to a project edge when
  a project only reads some of another's files: an edge selects it for all of
  them.
- **`llmlint-test` is its own Cargo workspace** (`llmlint-test/Cargo.toml`, its
  own `Cargo.lock`; the root lists it under `exclude`): its dependencies can
  never enter the published crate's resolution, lockfile or wheel, and a change
  to them selects only its own projects. It shares the toolchain and
  `target/`. It has its own `llmlint-test/release-plz.toml` (release-plz
  rejects overrides for packages outside the workspace it reads), releasing
  it under its own `llmlint-test-v*` tags through `release-llmlint-test.yml`,
  with the PR branch prefix `llmlint-test-release-`, because CI reads
  `release-plz-` as llmlint's own release PR.
- **`llmlint-ui` is its own Cargo workspace** too, so that installing llmlint brings no web
  server, and reads llmlint by path. It is released **with** llmlint, at its version, after
  llmlint's packages and the SDKs, by release.yml; `ui-release-inputs.sha256` stands for its
  files among the crate's, since Cargo packages nothing below another `Cargo.toml` and
  release-plz releases only where a packaged file changed.
- **llmlint holds nothing about testing rules.** llmlint-test may use llmlint's
  shapes, never the reverse, so llmlint stays small for everybody who writes no
  rule test; `tests/release-targets/ownership.rs` holds the line.
- **The root crate stays a root package, not a virtual manifest**: consumers fetch
  `assets/config_lint.yml` and `assets/llmlint.schema.json` from `main` by path,
  `include_str!`/`CARGO_MANIFEST_DIR` read `assets/` beside the manifest, and
  maturin, `cargo install --path .` and `--git` name the root.
- **No remote Nx cache**: local cache only, per checkout (`scripts/nx` pins
  `.nx/cache`); CI starts cold every run, so a cached result never stands in for
  a CI verdict.
- **Affected tier on merge-to-main, full sweep at release-prep** (not on every
  push or nightly): release-plz batches merges behind one release PR, so the
  commit that ships is swept there, and the release refuses a tree without a
  green sweep (`.github/scripts/ci-gate.sh verdict`). A manual dispatch is the
  recovery.
- **CI jobs are routed by the affected graph** (`.github/ci-route.mjs`): a job a
  change cannot reach is skipped, which GitHub reports as passing. The one PR job
  not routed is **visual-docs**: screencomp's reusable workflow publishes a
  gallery per PR head and has no way to skip capture yet, so it runs on every
  PR. Jobs judging the diff (`llmlint`, notignored) or the title route
  themselves.
- **The e2e suite stands the oneharness subprocess in with a fixture**
  (`tests/mock-oneharness/`): it is the one genuinely external boundary, and the
  real oneharness is driven by `real-oneharness` and `live`.
- **The install jobs use a stock stable toolchain and `cargo install --path .`**:
  they stand in for an end user's machine building the checked-out source,
  which no published install command can do before a release.
- **Live runs skip fork PRs and other repositories**: forks receive no secrets,
  so a run there could only fail on missing credentials; a run with credentials
  still fails hard on a missing CLI, auth or oneharness.
- **No `cargo-dist`** (release.yml's matrix already ships checksummed binaries),
  **no heavy pre-commit framework or direnv**, and **MSRV is advisory** (`just
  msrv`, not a CI gate).
- **crates.io and PyPI publishing** run from release.yml, decoupled from
  release-plz (`publish = false` there); see `.github/AGENTS.md`.
- **Coverage bar: 95% lines** for the Rust crate; **50% lines for shell**, below
  `languages/bash.md`'s 95% for the reason under "Shell", and enforced. The
  Rust floor is **per Cargo workspace**: llmlint-test's own 95% is
  `llmlint-test-e2e:coverage` (profiles in `target/llmlint-test-cov`) and
  llmlint-ui's `llmlint-ui-api:coverage` (`target/llmlint-ui-cov`), so neither's
  change re-runs llmlint's union, nor clears its profiles.
- **Mac budgets (`.github/budgets.yaml`)**: jobs-per-run stays a budget beside
  runs-per-change: one run can hold several shared Mac slots within the run
  bound. The pool-maintenance measurement and its tests stay beside the
  journeys they time, outside `pool-maintenance/budget/`: moving them would let
  a coverage or shell-tooling edit select the budget and spend its two builds.

## Command surface

Use the `just` recipes (`just --list`); do not hand-roll equivalents. The ones
with judgment attached:

- `just setup` provisions a bare machine (then `just bootstrap`); `just
  setup-check` is the fast readiness check; CI calls `just bootstrap` after
  installing the toolchain its own way. Details: `scripts/AGENTS.md`.
- `just check` is the gate, delegated to Nx: with no flag the **affected tier**
  from an explicit base (`NX_BASE` — a ref name or commit SHA only — else the
  merge base with `origin/main`); `--all` the **full sweep**. It must pass
  before any commit or PR. `just check-portable` is the macOS/Windows part,
  unmeasured and without the shell tools.
- Outside the gate tiers, each run by its own recipe or workflow: `deps-check`
  (needs the advisory DB), `test-release-targets`, `test-fingerprint-version`,
  `test-oneharness`, `live-claude` (paid), `win-color`, the bench and screenshot
  recipes (informational), `lint-live` (ad hoc).
- **LLM-judge tier (dogfood)**: `just lint-llm-validate` (model-free) and `just
  lint-llm-diff <base>` run the released llmlint (`just setup-llmlint`) against
  `llmlint.yml` + `oneharness.toml`. CI's `llmlint` job runs both and fails
  without its harness key, never a green no-op.

## Shell

- **Target shell: bash** on Linux and macOS: `#!/usr/bin/env bash` with `set -euo
  pipefail`, except the setup scripts noted at their heads and
  `scripts/install.sh`, the public `curl | sh` installer, which stays POSIX `sh`.
- **Toolchain, pinned once**: shfmt and shellcheck in the justfile (run through
  `tools/shell/shell.sh` in every shell project's `format`/`lint`), bashcov in
  `Gemfile.lock`, Ruby in `.tool-versions`. Style lives in `.editorconfig`. Fix a
  finding at its site; a `# shellcheck disable=` carries its reason.
- **Floor: 50% lines**, approved against a measured 51.81% less headroom; what
  keeps it below 95% (network installs, the paid tier, the informational
  harnesses, POSIX `install.sh`) and the per-script measurement are in
  `tools/coverage/AGENTS.md`. Raise it as journeys land; never lower it or
  exclude a script to pass.

## Commits, releases, and merging

- **Squash-merge only, via PR, with auto-merge** (`gh pr merge --auto
  --squash`); the PR title is the squash subject. PRs follow
  `.github/pull_request_template.md`.
- **Required status checks** — the fixed context contract: `gate`, `deny`,
  `pr-title`, `cross (macos-latest)`, `cross (windows-latest)`,
  `install (ubuntu-latest)`, `install (macos-latest)`,
  `install (windows-latest)`, `visual-docs / report (x86_64)`,
  `visual-docs / report (arm64)` and `llmlint` (the judged tier, required so
  auto-merge cannot land past a red judge run). A ci-workflows journey holds the
  workflows to these names: each must report on every PR — run, or skipped by
  the route — so a required job is a named single job, never a matrix (a skipped
  matrix job reports only its unexpanded name). Branch protection is applied
  off-repo (`setup_github_governance.py --verify`).
- **Gate tiers in CI**: a PR and a push to `main` run the affected tier in `gate`
  and `cross`; the release-plz release PR (and a manual dispatch) runs the full
  sweep. release.yml re-runs no lint or test: its `verdict` job needs a green
  sweep of the released tree.
- **Releases**: Conventional Commits drive release-plz (pre-1.0: `feat`→minor,
  `fix`/`perf`→patch, `!`/BREAKING→minor; `docs`/`test`/`chore`/`ci`→none). Don't
  hand-bump the version or `CHANGELOG.md`.

## Invariants (non-negotiable)

- The gate is strict: no warnings-only mode. A diagnostic is an error or is
  suppressed with a documented, tracked rationale.
- **Tests are realistic, not mocked, and complete, not minimal**: the layer under
  test is llmlint, driven as a user drives it; only the oneharness subprocess is
  stood in. A feature is done when every journey, happy path and failure, lands
  (the list is `tests/e2e/AGENTS.md`).
- Validate all external / IO inputs at the boundary; a bad config is a clear
  exit-2 error, never a silent skip.
- Keep the artifact portable across Linux, macOS, and Windows.
- Do not commit secrets, credentials, PII, or customer data.
- `src/domain/` stays pure; all I/O lives in `src/io/` (see `src/AGENTS.md`).

## Scripts and output are context

Recipes and scripts are quiet on success — a line or nothing. On failure,
preserve the exact error (paths, rule names, exit codes) and suggest the next
action. When a routine command joins the workflow, add it, narrowly, to the
allowlist in `.claude/settings.json`.

## After the main task: refine and hand off

After the user's task, propose only materially helpful follow-ups, each with its
likely impact: a manual step that should be a script or recipe, a constraint
worth recording here or in a nested AGENTS.md, guidance general enough for a
shared skill, or e2e journeys and fixtures that would improve visibility. If
nothing qualifies, say so and stop.
