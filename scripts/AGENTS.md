# scripts/AGENTS.md — the repo-tooling project

The repository's own tooling: machine setup and the session hook
(`setup*.sh`, `session-setup.sh`), the Nx wrapper and gate plumbing (`nx`,
`nx-base.sh`, `nx-tier.sh`, `bun.sh`), the pinned actionlint installer and the
workflow lint the ci-workflows project runs, the llmlint-tier installer, and two
files whose paths are published contracts and so stay here: `install.sh` (the
README's `curl | sh` URL) and `release-probe.sh` (named by
`release-targets.toml`). The offline journeys over them are `tests/tooling.rs`,
this project's `test` target (run under the shell coverage driver); shfmt and
shellcheck over every script here run in its `format` and `lint`, beside cargo
fmt and clippy. `setup-lib.sh` is sourced only by scripts in this project, so it
needs no project or edge of its own.

- **Gate plumbing.** Each gate recipe runs `nx affected` or `nx run-many --all`
  itself, as `nx-tier.sh` decides: no flag prints the explicit base `nx-base.sh`
  derives (the affected tier), `--all` prints `all` (the full sweep), and any
  other flag is refused before a target runs. `nx-base.sh` takes `NX_BASE` only
  as a plain ref name or a commit SHA that resolves, else the merge base with
  `origin/main` — never Nx's implicit default. `nx` runs Nx on the
  `.tool-versions` bun with no daemon, cloud or TUI. A new gate recipe follows
  the same shape (the `GateRepo` journeys in `tests/tooling.rs` drive the real
  recipes), never a loop of its own.

## Workflow lint (`scripts/lint-workflows.sh`, `scripts/install-actionlint.sh`)

Their journeys stand in only what a test cannot own: the host (`uname`),
rhysd's release server, and, where the journey is about how the lint script
treats actionlint's answer, the `actionlint` binary.

## Setup and the session hook

- `just setup` (or `./scripts/setup.sh` on a machine with no `just`) is
  idempotent and stamped (`.dev/setup.stamp`); `scripts/setup-lib.sh`
  (`REQUIRED_BINS` + a fingerprint of the toolchain and tool pins) is the one
  source of "ready", so bumping a pin invalidates the stamp. Setup ensures
  `just` before anything else, checks for Node and Ruby but does not install
  them, prints one line on success and stops naming any step that fails.
- The Claude Code **SessionStart hook** (`session-setup.sh`) never blocks the
  session and does nothing under `CI`: when not ready it launches itself
  detached, and that one job runs `setup.sh` and only then puts the **released**
  llmlint on PATH for dogfooding (pip-installing `llmlint-cli` into
  `.dev/llmlint-venv`, which works where github.com is blocked but PyPI is not).
  Its lock is a `mkdir` under `.dev/`, not `flock`, which macOS does not ship.
  `LLMLINT_NO_AUTO_SETUP=1` only advises; `LLMLINT_SKIP_SETUP=1` does nothing.
