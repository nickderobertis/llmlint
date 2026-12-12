#!/usr/bin/env bash
# llmlint local setup — make a fresh machine ready to run the quality gate.
#
# Idempotent and safe to re-run. It:
#   1. ensures `just` (the task runner), pinned to .tool-versions, via the
#      official prebuilt installer (no slow `cargo install just` compile), first,
#      so a session whose later steps fail can still run the recipes,
#   2. checks Node is present (Nx runs on it) and Ruby with Bundler (they run
#      bashcov, the shell coverage tool); setup installs neither,
#   3. ensures rustup + the pinned toolchain — rust-toolchain.toml stays the
#      source of truth; rustup just realises it,
#   4. ensures the cargo subcommands the gate drives — cargo-nextest and
#      cargo-llvm-cov — pinned to the justfile,
#   5. ensures the pinned `actionlint` (the gate's workflow linter) via
#      `just actionlint-tools` (prebuilt release, digest-verified),
#   6. fetches dependencies, adds toolchain components, and installs the pinned
#      bun + the locked Nx, the pinned shfmt + shellcheck, the locked bashcov
#      and the released oneharness builds llmlint-test/oneharness-version and
#      the justfile's oneharness-cli-report-version pin (from PyPI; Python 3 is
#      a prerequisite) via `just bootstrap`,
#   7. records a setup stamp for the fast session check (scripts/setup-check.sh).
#
# Quiet on success apart from one closing line; a failed step stops setup with a
# message naming it, and writes no stamp.
#
# It does NOT install oneharness (a separate *runtime* prerequisite) or
# cargo-deny/cargo-machete (only `just deps-check` needs those, and that needs a
# network advisory DB) — `just doctor` / `just deps-check` report those.
#
# Fresh machine (no `just` yet):  ./scripts/setup.sh
# Once `just` is available:        just setup
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)" || {
  echo "setup: cannot resolve the repository root from ${BASH_SOURCE[0]}; run it from an intact checkout." >&2
  exit 1
}
cd "$ROOT"
# shellcheck source=scripts/setup-lib.sh
. scripts/setup-lib.sh
_load_tool_env

have() { command -v "$1" >/dev/null 2>&1; }

fail() {
  printf 'setup: %s\n' "$*" >&2
  exit 1
}

step() {
  local name="$1"
  shift
  "$@" || fail "$name failed (exit $?, output above); fix that and re-run ./scripts/setup.sh"
}

# The official installer piped to a shell; pipefail makes a failed download fail
# the step rather than hand the shell an empty script.
fetch_and_run() {
  local url="$1"
  shift
  curl --proto '=https' --tlsv1.2 -sSf "$url" | "$@"
}

ensure_just() {
  have just && return 0
  have curl || fail "curl is required to install just; install curl, then re-run ./scripts/setup.sh"
  local line ver
  # grep exits 1 when .tool-versions pins no just (install the latest), 2 when
  # it cannot read the file.
  line="$(grep -E '^just[[:space:]]' .tool-versions)" || [ $? -eq 1 ] \
    || fail "cannot read .tool-versions (above) for the just pin; restore it from git, then re-run ./scripts/setup.sh"
  ver="${line#just}"
  ver="${ver#"${ver%%[![:space:]]*}"}"
  ver="${ver%%[[:space:]]*}"
  mkdir -p "$LOCAL_BIN" || fail "cannot create $LOCAL_BIN to install just into; make it writable, then re-run ./scripts/setup.sh"
  local args=(--to "$LOCAL_BIN")
  if [ -n "$ver" ]; then args+=(--tag "$ver"); fi
  step "installing just ${ver:-latest} into $LOCAL_BIN" \
    fetch_and_run https://just.systems/install.sh bash -s -- "${args[@]}"
  _load_tool_env
  have just || fail "the just installer finished but just is not in $LOCAL_BIN; install just ${ver:-latest} by hand, then re-run ./scripts/setup.sh"
}

ensure_node() {
  have node && return 0
  fail "Node is required to run Nx (the gate orchestrator); install Node (LTS) from https://nodejs.org or your package manager, then re-run ./scripts/setup.sh"
}

ensure_ruby() {
  have ruby && have bundle && return 0
  fail "Ruby with Bundler is required to run bashcov (the shell coverage tool); install Ruby (the .tool-versions pin) from https://www.ruby-lang.org or your package manager, then re-run ./scripts/setup.sh"
}

ensure_rust() {
  if ! have rustup; then
    have curl || fail "curl is required to install rustup; install curl, then re-run ./scripts/setup.sh"
    step "installing rustup" \
      fetch_and_run https://sh.rustup.rs sh -s -- -y --profile minimal --no-modify-path
    _load_tool_env
  fi
  # Realise the pinned channel + components declared in rust-toolchain.toml.
  step "installing the rust-toolchain.toml toolchain (rustup show)" rustup show >/dev/null
}

# Install a pinned cargo subcommand only when its binary is missing, so an
# already-provisioned machine (and CI, where the install action pre-installs the
# latest) is a no-op. The justfile holds the pin.
ensure_cargo_tool() {
  local bin="$1" crate="$2" pin="$3"
  have "$bin" && return 0
  local args=(install --quiet "$crate" --locked)
  if [ -n "$pin" ]; then args+=(--version "$pin"); fi
  step "cargo install $crate ${pin:-latest}" cargo "${args[@]}"
}

main() {
  ensure_just
  ensure_node
  ensure_ruby
  ensure_rust
  ensure_cargo_tool cargo-nextest cargo-nextest "$(_justfile_pin nextest)"
  ensure_cargo_tool cargo-llvm-cov cargo-llvm-cov "$(_justfile_pin llvmcov)"
  step "just actionlint-tools" just actionlint-tools
  step "just bootstrap" just bootstrap
  _write_stamp
  if [ -n "$(_missing_bins "$OPTIONAL_BINS")" ]; then
    # shellcheck disable=SC2016  # the backticks are literal command names in the message.
    echo 'setup: ready (oneharness is not on PATH; only live runs need it, see `just doctor`)'
  else
    echo "setup: ready"
  fi
}

main "$@"
