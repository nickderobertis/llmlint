# Canonical command surface for llmlint.
#
# `just setup` provisions a bare machine from a fresh clone; `just bootstrap` is
# its cargo-level step (also called directly by CI). `just check` is the full
# quality gate and fails on any issue (no warnings-only mode). Recipes are quiet
# on success and specific on failure.
#
# The gate recipes (check, test, lint, lint-workflows, fmt-check,
# format, doc) DELEGATE to Nx (scripts/nx runs it on the pinned bun): each project
# declares what its targets do (cargo fmt, shfmt, clippy, shellcheck, nextest
# under cargo-llvm-cov or bashcov, actionlint), and the root only chooses which
# projects run them.
# scripts/nx-tier.sh picks the tier: with no flag the AFFECTED tier — `nx
# affected` from the explicit base scripts/nx-base.sh prints (NX_BASE, validated,
# else the merge base with origin/main); `--all` the FULL SWEEP (`nx run-many
# --all`). See AGENTS.md "Commits, releases, and merging" for which CI run uses
# which tier.

set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

# Pinned cargo dev tools that the gate drives but the toolchain doesn't ship.
# `scripts/setup.sh` installs these (reading the pins here); CI installs the
# latest of each via taiki-e/install-action. Keep in sync with that workflow.
nextest-version := "0.9.137"
llvmcov-version := "0.8.7"

# The GitHub Actions workflow linter `lint-workflows` (hence `check`) runs.
# `scripts/install-actionlint.sh` installs this pin from the prebuilt release,
# verified against the digests in `scripts/actionlint.sha256` (refresh those when
# this moves); `just setup`, `just actionlint-tools`, and CI's gate job all use it.
actionlint-version := "1.7.12"

# The shell toolchain every shell project's `format` and `lint` targets run
# through tools/shell/shell.sh, which refuses any other version.
# `tools/shell/install-shell-tools.sh` installs these pins from the prebuilt
# releases, verified against tools/shell/shell-tools.sha256 (refresh it when they
# move); `just bootstrap` (hence `just setup` and CI) and `just shell-tools` run it.
# The shell coverage tool, bashcov, is pinned in the root Gemfile.lock.
shfmt-version := "3.14.1"
shellcheck-version := "0.11.0"

# Tools for the informational performance suite (`bench*`, `profile`). NOT part
# of the gate or `just setup`: benchmarks measure, they don't block. CI's
# Performance workflow installs the latest of each via taiki-e/install-action;
# locally, `just bench-tools` installs these pins on demand.
hyperfine-version := "1.20.0"
critcmp-version := "0.1.8"
samply-version := "0.13.1"

# Renderer for the terminal screenshots (`just screenshots`). NOT part of the
# gate or `just setup`: screenshots are informational, like the benches. CI's
# Visual-docs workflow installs the same pinned version from the prebuilt release
# matching its runner's arch (`screenshots/ci-install-freeze.sh`, whose pin a
# journey holds equal to this one); `just screenshots-tools` installs it locally
# on demand. screencomp (the classify/gallery/PR-comment tool) is installed
# separately — see https://github.com/nickderobertis/screencomp.
freeze-version := "0.2.2"

# List available recipes.
default:
    @just --list

# Idempotent. With no `just` yet, run `./scripts/setup.sh` directly instead.
# One-command machine setup: rustup + pinned toolchain, just, cargo dev tools.
setup:
    @bash scripts/setup.sh

# Exit 0 when ready, else exit 1 with the reason and the fix. No installs.
# Fast, install-free dev-environment readiness check (also run by the hook).
setup-check:
    @bash scripts/setup-check.sh

# CI calls this directly after installing the toolchain + tools its own way.
# Fetch deps, add toolchain components, install the pinned bun + the locked Nx,
# the pinned uv + the locked Python environment,
# the pinned shfmt + shellcheck, the locked bashcov (Ruby is a prerequisite), and
# two released oneharness builds (Python 3 is a prerequisite): the one
# llmlint-test's judge reader is reconciled with (pinned in
# llmlint-test/oneharness-version) and the report release `oneharness-report:test`
# runs `llmlint fingerprint` against (`oneharness-cli-report-version`), with the
# onevcs and the older llmlint `llmlint-e2e-released:test` also drives.
bootstrap:
    rustup show active-toolchain
    rustup component add rustfmt clippy llvm-tools
    cargo fetch --locked
    just workspace-tools
    bash tools/shell/install-shell-tools.sh
    bash tools/coverage/shcov.sh install
    bash pool-maintenance/install-pruner.sh
    bash tests/real-oneharness/install-oneharness.sh llmlint-test-oneharness-version >/dev/null
    bash tests/real-oneharness/install-oneharness.sh oneharness-cli-report-version >/dev/null
    bash tests/real-oneharness/install-released.sh onevcs-cli-version >/dev/null
    bash tests/real-oneharness/install-released.sh older-llmlint-cli-version >/dev/null
    bash .github/scripts/install-release-plz.sh >/dev/null || [ $? -eq 3 ]

# The pinned Bun, Nx and Python tools, which are all that building the SDKs needs.
workspace-tools:
    bash scripts/bun.sh ensure
    bash scripts/nx --version >/dev/null
    "$(bash scripts/bun.sh path)" tools/python/uv.mjs ensure

# A release calls it on a machine nothing is bootstrapped on.
# Build both SDKs of one tool as its release publishes them (llmlint's by default).
build-sdks projects="sdk-typescript,sdk-python": workspace-tools
    bash scripts/nx run-many -t build --projects="{{projects}}"

# Remove superseded cargo builds older than 2 days from every target dir, keeping
# each unit's newest build and every build from the last 2 days: the pass
# onevcs.toml declares for idle warm-pool slots (pins in pool-maintenance/pins.sh).
pool-maintenance:
    @bash pool-maintenance/maintain.sh

# Every project's host-labelled budgets (the uncached `budgets-host` targets),
# whatever the tier: the pool-maintenance project's pass of the recipe above,
# timed by pool-maintenance/measure.sh, which builds the workspace twice. `check`
# runs them only for affected projects, and pool-maintenance's inputs are only
# what moves that figure, so an ordinary change never pays for its two builds.
budgets-host:
    @bash scripts/nx run-many --all -t budgets-host

# llmlint: ignore-block[diagnostics_error_or_absent] compiler warnings already fail these gates: their `lint` target is `cargo clippy --all-targets -- -D warnings` over every crate, which compiles and denies the same diagnostics the build and test targets would emit; forcing RUSTFLAGS here would also rebuild every artifact the cache and the cross jobs share
# Full quality gate: format check (cargo fmt, shfmt, biome), clippy, shellcheck,
# biome and the project-boundary check, actionlint, tsc, build, every project's
# tests (unit, e2e, the offline release-targets and script journeys) with the Rust coverage-measured
# ones under cargo-llvm-cov and the script journeys under bashcov, docs, and the
# coverage targets: the 95% Rust line floor over the union, and the shell line
# floor over the merged shell records. The affected tier by default; `just check
# --all` is the full sweep. Fails on any issue.
[positional-arguments]
check *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t format lint lint-workflows typecheck build test doc coverage budgets budgets-host; \
    else \
      bash scripts/nx affected --base="$tier" -t format lint lint-workflows typecheck build test doc coverage budgets budgets-host; \
    fi
    @[ ! -f budgets.yaml ] || "$(bash scripts/bun.sh path)" x onebudgetspec check budgets.yaml
    @echo "check: ok"

# The onebudgetspec budgets alone, at a tier: every affected project's `budgets`
# and host-labelled `budgets-host` targets, then the root budgets.yaml when there
# is one. `check` runs the same targets in its own Nx invocation.
[positional-arguments]
budgets *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t budgets budgets-host; \
    else \
      bash scripts/nx affected --base="$tier" -t budgets budgets-host; \
    fi
    @[ ! -f budgets.yaml ] || "$(bash scripts/bun.sh path)" x onebudgetspec check budgets.yaml

# The portable part of the gate, which CI's macOS/Windows `cross` jobs run:
# cargo fmt, clippy and the boundary check, and every test unmeasured
# (LLMLINT_COVERAGE=off). Coverage, shfmt, shellcheck (LLMLINT_SHELL_TOOLS=off)
# and actionlint are platform-independent and run in `check` on Linux, and so do
# coverage-driver's tests, which drive the instrumented toolchain (cargo-llvm-cov),
# shell-tools' tests, which drive the pinned shfmt and shellcheck and the Unix
# tool installer, and release-plz's journeys, which drive the pinned release-plz
# that release-plz.yml runs only on Linux (Windows has no pinned build, so
# there they compile to no test at all), and ui-e2e's and llmlint-ui-explorer-e2e's
# journeys, which drive a browser whose pages are the same everywhere: the cross jobs
# install none of them. llmlint-ui-packaging builds the packages for Linux alone.
# history-scale's measurement feeds budgets, which only `check` reads, and
# llmlint-test-history-scale makes the same made-up history on every platform.
# Same tier flag as `check`.
[positional-arguments]
check-portable *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    export LLMLINT_COVERAGE=off LLMLINT_SHELL_TOOLS=off; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t format lint test --exclude=coverage-driver,shell-tools,release-plz,history-scale,llmlint-test-history-scale,ui-e2e,llmlint-ui-explorer-e2e,llmlint-ui-packaging; \
    else \
      bash scripts/nx affected --base="$tier" -t format lint test --exclude=coverage-driver,shell-tools,release-plz,history-scale,llmlint-test-history-scale,ui-e2e,llmlint-ui-explorer-e2e,llmlint-ui-packaging; \
    fi
    @echo "check-portable: ok"
# llmlint: ignore-end[diagnostics_error_or_absent]

# The test targets (each coverage-measured one writes its profiles; no floor).
[positional-arguments]
test *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t test; \
    else \
      bash scripts/nx affected --base="$tier" -t test; \
    fi

# Lint: clippy per crate (-D warnings), shellcheck over each shell project's
# scripts, and the project-boundary check. Workflow lint is `lint-workflows`
# (separate so the macOS/Windows cross jobs can run this one without actionlint);
# `check` runs both.
[positional-arguments]
lint *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t lint; \
    else \
      bash scripts/nx affected --base="$tier" -t lint; \
    fi

# Type-check the TypeScript projects (tsc; bun runs their code without checking it).
[positional-arguments]
typecheck *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t typecheck; \
    else \
      bash scripts/nx affected --base="$tier" -t typecheck; \
    fi

# Format the affected projects in place — cargo fmt and shfmt (`--all` for every
# project).
[positional-arguments]
format *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t format --configuration=write; \
    else \
      bash scripts/nx affected --base="$tier" -t format --configuration=write; \
    fi

# Verify formatting without modifying files (the gate's `format` target).
[positional-arguments]
fmt-check *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t format; \
    else \
      bash scripts/nx affected --base="$tier" -t format; \
    fi

# Build the docs with warnings denied (kept in the gate so doc links don't rot).
[positional-arguments]
doc *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t doc; \
    else \
      bash scripts/nx affected --base="$tier" -t doc; \
    fi

# Every coverage-measured project's tests under cargo-llvm-cov, then the 95% line
# floor over their union; and every shell-measured project's tests under bashcov,
# then the shell line floor over their merged records (lower either only with a
# documented reason in AGENTS.md).
coverage:
    @bash scripts/nx run-many -t coverage --projects=coverage,shell-coverage

# Install the pinned shfmt and shellcheck into ~/.local/bin; a no-op when they are there.
shell-tools:
    @bash tools/shell/install-shell-tools.sh

# Install the Chromium that the browser journeys (ui-e2e, llmlint-ui-explorer-e2e) drive, at the
# version their pinned Playwright names; a no-op when it is there.
ui-browser:
    @"$(bash scripts/bun.sh path)" run --cwd llmlint-ui/packages/ui-e2e playwright install chromium

# Build the page and the program that serves it, and serve this machine's own history;
# extra arguments go to `llmlint-ui serve`.
[positional-arguments]
ui *args:
    @bash scripts/nx run ui-explorer:build
    @cargo run --quiet --release --manifest-path llmlint-ui/Cargo.toml -- serve "$@"

# actionlint over every workflow (the ci-workflows project); part of `check`.
# Fix a workflow finding at its site rather than suppress it.
[positional-arguments]
lint-workflows *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t lint-workflows; \
    else \
      bash scripts/nx affected --base="$tier" -t lint-workflows; \
    fi

# Install the pinned actionlint into ~/.local/bin; a no-op when it is already there.
actionlint-tools:
    @bash scripts/install-actionlint.sh

# The end-to-end binary journeys alone (also in `check`); builds the binary and
# the fixture first.
test-e2e:
    @bash scripts/nx run llmlint-e2e:test

# The release declaration's network tier: the `#[ignore]`-d tests reconciling
# the restated release-target schema against onevcs's canonical one and probing
# live crates.io/PyPI (the offline tests are the release-targets project's
# `test`, in the gate tiers). The `.github/workflows/release-targets.yml`
# workflow runs this.
test-release-targets:
    @bash scripts/nx run release-targets:network

# Prove llmlint's own version is in `llmlint fingerprint` (the fingerprint-version
# project's `version-proof`): builds a second llmlint from a scratch copy with only
# Cargo.toml's version changed. Outside the gate tiers; the Fingerprint version
# workflow runs it.
test-fingerprint-version:
    @bash scripts/nx run fingerprint-version:version-proof

# The native release-packaging journeys, each project's `packaging` target:
# release-packaging (llmlint's release builder run for the host target with the
# real compiler, maturin and pip, and, on an Apple Silicon Mac, release.yml's
# `darwin` job) and llmlint-test-packaging (llmlint-test's archive and wheel
# built, installed and run). Tiered like `check`: the affected ones from
# NX_BASE (else the merge base with origin/main), or every one with `--all`.
# Outside the gate tiers; CI's `macos` lane runs it. Needs the pyproject.toml
# build backend (maturin) installed.
[positional-arguments]
test-packaging *flags:
    @tier="$(bash scripts/nx-tier.sh "$@")"; \
    if [ "$tier" = all ]; then \
      bash scripts/nx run-many --all -t packaging; \
    else \
      bash scripts/nx affected --base="$tier" -t packaging; \
    fi

# The real-oneharness tier: `tests/real-oneharness/`'s `#[ignore]`-d tests, which
# feed the `--config` list llmlint forwards to the released oneharness's own
# `oneharness config --format json` and assert which file's settings win. Free and
# model-free, but installs `oneharness-cli` from PyPI (network), so it is outside
# the gate tiers. The pin is the multi-file floor (a test holds them equal).
oneharness-cli-version := "0.18.0"
# The release whose `oneharness config` report shape (its domain entries and
# `answer_settings`) the mock oneharness reproduces; the tier's report journeys,
# `fingerprint --judgment` among them, run against it, and `just bootstrap`
# installs it so the gate's `oneharness-report:test` runs `llmlint fingerprint` on
# it too.
oneharness-cli-report-version := "0.38.2"
# The first onevcs whose `link` turns an answer's facts into addresses: llmlint's
# `history::MIN_ONEVCS`, which `llmlint-e2e-released:test` holds this to.
onevcs-cli-version := "0.80.0"
# A released llmlint from before history moved out of the shared folder, which it
# deletes down to 100 records. Never raise it past 0.4.25.
older-llmlint-cli-version := "0.4.25"

test-oneharness:
    @bash scripts/nx run real-oneharness:network

# Dogfood the version-bump check on llmlint's own versioned plugin
# (`assets/config_lint.yml`, which no standard config glob matches, so it is named
# explicitly). Fails if it changed vs the base without a `version:` bump. Out of
# `check`: it needs a base ref (default `origin/main`, the PR base) and network to
# resolve it, so CI runs it against the PR base. The base is a positional arg —
# override it with `just check-version-bump <ref>`.
check-version-bump base="origin/main":
    @CHECK_VERSION_BUMP_BASE={{quote(base)}} bash scripts/nx run config-lint-plugin:check-version-bump

# Advisory + license audit and unused-dependency check: each Cargo workspace's
# `supply-chain` target — `workspace` (the root one) and `llmlint-test` (its own
# workspace and lockfile); name either to audit just it. Separate from `check`:
# `cargo deny` needs a network-fetched advisory DB.
[positional-arguments]
deps-check *projects:
    @command -v cargo-deny >/dev/null || { echo "cargo-deny not installed: cargo install cargo-deny --locked" >&2; exit 1; }
    @command -v cargo-machete >/dev/null || { echo "cargo-machete not installed: cargo install cargo-machete --locked" >&2; exit 1; }
    @[ "$#" -gt 0 ] || set -- workspace llmlint-test llmlint-ui; \
    for p in "$@"; do case "$p" in workspace|llmlint-test|llmlint-ui) ;; *) echo "deps-check: unknown project '$p'; name workspace, llmlint-test and/or llmlint-ui" >&2; exit 2 ;; esac; done; \
    IFS=,; bash scripts/nx run-many -t supply-chain --projects="$*"

# Upgrade dependencies in both Cargo workspaces (the root one and llmlint-test's,
# which has its own lockfile), the bun workspace and the uv workspace, then re-run the gate as a
# full sweep (an upgrade can reach anything).
upgrade:
    cargo update
    cargo update --manifest-path llmlint-test/Cargo.toml
    cargo update --manifest-path llmlint-ui/Cargo.toml
    node llmlint-ui/release/inputs.mjs
    "$(bash scripts/bun.sh path)" update
    "$(bash scripts/bun.sh path)" tools/python/uv.mjs uv lock --upgrade
    "$(bash scripts/bun.sh path)" tools/python/uv.mjs ensure
    @just check --all

# Build under the declared MSRV (advisory; needs the 1.85 toolchain installed).
msrv:
    cargo +1.85 check --locked --workspace --all-targets

# Opt-in LIVE run against the real oneharness + a real, authenticated harness.
# Makes real (paid) model calls, so it is deliberately out of `check` and CI.
# Example: `just lint-live --cwd ../some-repo`.
lint-live *ARGS:
    cargo run -- {{ARGS}}

# --- LIVE e2e: built llmlint -> real oneharness -> a real harness -------------
# The live analogue of the hermetic e2e suite: `just check` drives a mock
# oneharness, this drives the whole stack end to end (`tests/live/live-claude.sh`).
# It proves the built binary + oneharness + a real harness work together; the CI
# workflow (`.github/workflows/live.yml`) runs it on Linux, macOS, and Windows.
# Harness breadth is oneharness's test surface, so one canonical harness
# (claude-code) is enough here. Expects the harness configured, so a missing
# CLI/auth/oneharness is a HARD FAILURE, not a skip. Real (paid) model calls — out
# of the `check` gate. Model via `CLAUDE_E2E_MODEL` (see `tests/live/AGENTS.md`).

# The full stack end to end (builds the release binary first, like a real user).
# Fails if the harness CLI + auth aren't set up.
live-claude:
    @bash scripts/nx run live:live

# Windows-only: prove the colorized report actually RENDERS on a real Windows
# console (cell attributes are red/green), not just that ANSI bytes are emitted.
# Drives the release binary against the mock-oneharness fixture (no model, no
# cost), so it is deterministic and free; the CI workflow
# (`.github/workflows/win-color.yml`) runs it on windows-latest. The hermetic e2e
# + screenshots only assert ANSI is *emitted* (platform-independent); this asserts
# a Windows console *interprets* it. A rendering regression is a HARD FAILURE.
win-color:
    @bash scripts/nx run win-color:win-color

# Verbose, install-free diagnostics (kept out of the gate).
doctor:
    rustc --version
    cargo --version
    oneharness --version || echo "oneharness not installed (it is a runtime prerequisite)"

# Run the CLI through cargo, e.g. `just run -- --help`.
run *ARGS:
    cargo run --quiet -- {{ARGS}}

# --- Performance suite (informational; never part of `check` or CI's gate) ----
# Benchmarks are non-deterministic on shared hardware, so they measure rather
# than gate — like the live `lint-live` check. `just check`/clippy already
# type-check `benches/`, so the bench can't rot without a phase of its own.

# Install the benchmark + profiling tools (hyperfine, critcmp, samply), pinned.
# On-demand only: not run by `just setup` (the gate doesn't need these).
bench-tools:
    @command -v cargo-binstall >/dev/null || { echo "cargo-binstall not found: see https://github.com/cargo-bins/cargo-binstall, or 'cargo install' each tool" >&2; exit 1; }
    cargo binstall --no-confirm --disable-telemetry hyperfine@{{hyperfine-version}} critcmp@{{critcmp-version}} samply@{{samply-version}}

# Engine micro-benchmarks (Criterion), saved as BASELINE (default `current`, what
# bench-compare reads); extra arguments go to Criterion (e.g. --measurement-time 3).
[positional-arguments]
bench baseline="current" *criterion_args:
    @for a in "$@"; do printf '%s' "$a" | grep -Eq '^[A-Za-z0-9_./=:-]+$' || { printf "bench: argument '%s' is not a plain baseline name or Criterion option; use letters, digits and _./=:- only (e.g. just bench current --measurement-time 3)\n" "$a" >&2; exit 2; }; done
    @bash scripts/nx run bench:bench -- --save-baseline "$@"

# Save current engine benchmarks as the `base` baseline (run on the comparison point).
bench-base:
    @just bench base

# Diff the latest `bench` run against `base` (run `bench-base` first; needs critcmp).
bench-compare:
    critcmp base current

# End-to-end CLI latency for every command (hyperfine); writes target/bench/results.*.
bench-cli:
    @bash scripts/nx run bench:bench-cli

# Fast smoke check of the CLI benchmark harness (one run, no warmup, no stable numbers).
bench-cli-smoke:
    @bash scripts/nx run bench:bench-cli-smoke

# Deterministic engine allocation counts (counting allocator; exact, comparable across
# commits); also written to target/bench/allocs.md for the Performance report.
bench-allocs:
    @bash scripts/nx run bench:bench-allocs

# Deterministic end-to-end CLI instruction counts (cachegrind; Linux-only, needs valgrind).
bench-instructions:
    @bash scripts/nx run bench:bench-instructions

# Run the portable benchmark layers (Criterion + hyperfine + allocation counts).
bench-all: bench bench-cli bench-allocs

# Record a sampling/callgrind profile to find bottlenecks; see benches/profile.sh for modes.
[positional-arguments]
profile *ARGS:
    @for a in "$@"; do printf '%s' "$a" | grep -Eq '^[A-Za-z0-9_./=:-]+$' || { printf "profile: argument '%s' is not a plain mode, llmlint argument or bench filter; use letters, digits and _./=:- only (e.g. just profile cli lint)\n" "$a" >&2; exit 2; }; done
    @bash scripts/nx run bench:profile -- "$@"

# --- Terminal screenshots (informational; never part of `check` or CI's gate) -
# Deterministic SVGs of the real CLI output, rendered by `freeze` from a vendored
# pinned font, gated/galleried/PR-commented by screencomp (see screenshots/AGENTS.md).
# Regenerating is out of the gate, like the benches; CI's Visual-docs workflow owns
# the comparison — one job per lane in [capture].arches (x86_64 and arm64) — and the
# manual `just screenshots-bless` refreshes this host's baseline.

# Install the pinned screenshot renderer (`freeze`) on demand. Needs Go.
screenshots-tools:
    @command -v go >/dev/null || { echo "go not found: needed to install freeze; see https://go.dev/dl" >&2; exit 1; }
    go install github.com/charmbracelet/freeze@v{{freeze-version}}
    @echo "installed freeze to $(go env GOPATH)/bin (ensure it is on PATH)"

# Capture the screenshots: drive the real binary against the mock fixture, render
# each scene to shots/current/<arch>/ + docs/screenshots/. Needs `freeze` on PATH.
screenshots:
    @bash scripts/nx run screenshots:capture

# Regenerate the animated demo GIF (docs/screenshots/demo.gif — the README hero
# showing the live-progress view). Like the screenshots it drives the REAL release
# binary against the mock fixture, then renders faithful frames of the live view
# with the vendored JetBrains Mono font (Pillow only — no ttyd/ffmpeg). It is
# informational, NOT hash-gated (a GIF isn't byte-reproducible), so regenerate on
# demand and commit the result. Needs Python 3 + Pillow (`pip install Pillow`).
screenshots-gif:
    @command -v python3 >/dev/null || { echo "python3 not found: needed to render the demo GIF" >&2; exit 1; }
    @python3 -c "import PIL" 2>/dev/null || { echo "Pillow not installed: pip install Pillow" >&2; exit 1; }
    @bash scripts/nx run screenshots:gif

# Refresh the committed baseline manifest from a fresh capture (after an intended
# output change). Commit shots/baseline/*.json + docs/screenshots/ alongside.
#
# There is one lane per arch in [capture].arches (screencomp.toml), and this
# refreshes THIS host's lane only — an arm64 host rewrites shots/baseline/arm64.json,
# an x86_64 host shots/baseline/x86_64.json, each via screenshots/host-arch.sh so the
# capture and baseline use the same lane name. The shots are byte-identical
# across arches, so the other lane needs no local rewrite; CI's job for it is what
# checks the two agree.
screenshots-bless:
    @bash scripts/nx run screenshots:bless
    @echo "baseline refreshed for the $(bash screenshots/host-arch.sh) lane; commit shots/baseline/ + docs/screenshots/"

# Install/refresh the optional llmlint toolchain. Idempotent.
setup-llmlint:
    ./scripts/setup-llmlint.sh

# Optional LLM-as-judge lint; non-deterministic and out of `check`.
lint-llm *paths:
    llmlint {{paths}}

# Files whose only inline ignore-directive occurrences are *examples* — placeholder
# rule names in the docs, prompt template, ignore parser, its tests, the e2e
# fixture trees and the unknown-rule-ignore journeys (llmlint's and
# llmlint-test's) — not real
# suppressions. llmlint *defines* the ignore-directive syntax, so check-ignores
# can't tell an example from the real thing and flags them all. Keep this list
# current as those examples move between files.
ignore-scan-exclude := "README.md:src/AGENTS.md:tests/e2e/AGENTS.md:assets/default_template.md:scripts/setup-llmlint.sh:src/domain/ignore.rs:src/io/files.rs:src/commands/check_ignores.rs:src/errors.rs:src/domain/plan.rs:tests/e2e/main.rs:tests/e2e/reading_other_rules.rs:tests/e2e/shared_rule_sets.rs:llmlint-test/tests/e2e/journeys/commands.rs"

# Deterministic llmlint config/ignore/version-bump validation. The exclude above is
# applied via the LLMLINT_FILES_EXCLUDE env layer (issue #152: CLI > env > config;
# env adds to the config's `files.exclude` denylist) and scoped to this recipe
# only, so the LLM lint (`lint-llm-diff`) keeps full file coverage.
lint-llm-validate *args:
    PATH="$HOME/.local/bin:$PATH" LLMLINT_FILES_EXCLUDE="{{ignore-scan-exclude}}" llmlint validate {{args}}

# llmlint scoped to changed files since the merge-base with main. `--no-ignore-check`
# skips the deterministic ignore-directive *structure* gate here (the LLM judge still
# runs on every changed file, example-directive files included): `lint-llm-validate`
# above already runs that structural check with the `ignore-scan-exclude` denylist, so
# re-checking here would only re-trip on the excluded example-directive files.
lint-llm-diff base="origin/main" *args:
    llmlint --diff --diff-base "{{base}}" --no-ignore-check {{args}}
