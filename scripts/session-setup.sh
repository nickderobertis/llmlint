#!/usr/bin/env bash
# Claude Code SessionStart hook: a fast, NON-BLOCKING dev-environment check that
# auto-provisions when the environment is not ready.
#
# It must never run the install in the foreground. Provisioning takes minutes (a
# rustup toolchain download plus cargo-tool compiles), and doing that
# synchronously inside a SessionStart hook freezes the session until it finishes
# — the session waits on the hook. So when there is work to do this launches
# itself DETACHED (`--provision`) and returns at once with one line; stdout is
# injected as session context, so a ready environment stays silent.
#
# The detached job runs `scripts/setup.sh` first (which ensures `just` and the
# toolchain) and only then installs the *released* llmlint for dogfooding:
# `pip install llmlint-cli` ships the prebuilt binary from PyPI (reachable where
# github.com is not) into `.dev/llmlint-venv`, linked into the first writable
# directory of LLMLINT_LINK_DIRS (colon-separated; default
# /usr/local/bin:$HOME/.local/bin). One lock, a directory under .dev/ (mkdir is
# atomic on every platform, where `flock` does not ship with macOS), keeps two
# sessions started together from provisioning twice. Its log is .dev/setup.log.
#
# Escape hatches:
#   CI / GITHUB_ACTIONS      — do nothing (the runner provisions its own tools).
#   LLMLINT_SKIP_SETUP=1     — do nothing (no provisioning, no advice).
#   LLMLINT_NO_AUTO_SETUP=1  — advise running `just setup` instead of launching
#                              it; the agent provisions as a visible first step.
set -euo pipefail

if [ -n "${CI:-}" ] || [ -n "${GITHUB_ACTIONS:-}" ] || [ -n "${LLMLINT_SKIP_SETUP:-}" ]; then
  exit 0
fi

ROOT="${CLAUDE_PROJECT_DIR:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
cd "$ROOT" || {
  echo "session-setup: cannot enter $ROOT; open the session in an intact checkout." >&2
  exit 1
}
# shellcheck source=scripts/setup-lib.sh
. scripts/setup-lib.sh
_load_tool_env

readonly LOCK=.dev/provision.lock
readonly LOG=.dev/setup.log

# Hold $LOCK for the life of this shell, or return 1 when a live process holds
# it. A holder that died without releasing it (its pid is gone) is replaced.
take_lock() {
  local holder
  if ! mkdir "$LOCK" 2>/dev/null; then
    holder="$(cat "$LOCK/pid" 2>/dev/null || true)"
    # No pid yet means the holder is between its mkdir and its write: held.
    if [ -z "$holder" ] || kill -0 "$holder" 2>/dev/null; then
      return 1
    fi
    rm -rf "$LOCK"
    mkdir "$LOCK" 2>/dev/null || return 1
  fi
  trap 'rm -rf "$LOCK"' EXIT
  echo "$$" >"$LOCK/pid" || return 1
}

fail() {
  echo "session-setup: $*" >&2
  exit 1
}

# The released llmlint, from PyPI, linked onto PATH. Every step either succeeds
# or stops the job naming itself; nothing is linked unless the install worked.
install_llmlint() {
  local venv=.dev/llmlint-venv dir dirs
  command -v python3 >/dev/null 2>&1 \
    || fail "python3 is not on PATH, so the released llmlint was not installed; install Python 3, then start a new session (or run: pip install llmlint-cli)"
  python3 -m venv "$venv" \
    || fail "creating the llmlint venv ($venv) failed (above); remove $venv and start a new session"
  "$venv/bin/pip" install --quiet llmlint-cli \
    || fail "pip install llmlint-cli failed (above); check that PyPI is reachable, then start a new session"
  [ -x "$venv/bin/llmlint" ] \
    || fail "pip installed llmlint-cli but $venv/bin/llmlint is missing; remove $venv and start a new session"
  IFS=: read -r -a dirs <<<"${LLMLINT_LINK_DIRS:-/usr/local/bin:$HOME/.local/bin}"
  for dir in ${dirs[@]+"${dirs[@]}"}; do
    [ -n "$dir" ] || continue
    mkdir -p "$dir" 2>/dev/null || continue
    [ -w "$dir" ] || continue
    ln -sf "$PWD/$venv/bin/llmlint" "$dir/llmlint" && return 0
  done
  fail "no writable directory in ${LLMLINT_LINK_DIRS:-/usr/local/bin:$HOME/.local/bin} to link llmlint into; set LLMLINT_LINK_DIRS to one on PATH"
}

# The detached job: the toolchain first, then the llmlint install.
provision() {
  take_lock || exit 0
  # Only the job holding the lock writes the log, so a second session's job,
  # which stops here, cannot truncate it.
  exec >"$LOG" 2>&1
  if ! _check_ready; then
    bash scripts/setup.sh || fail "scripts/setup.sh failed (above), so llmlint was not installed; fix it and run: just setup"
  fi
  command -v llmlint >/dev/null 2>&1 || install_llmlint
}

if [ "${1:-}" = --provision ]; then
  provision
  exit 0
fi

ready=true
_check_ready || ready=false
if $ready && command -v llmlint >/dev/null 2>&1; then
  exit 0
fi

if ! $ready && [ -n "${LLMLINT_NO_AUTO_SETUP:-}" ]; then
  echo "[llmlint] Dev environment not set up (${REASON}). ACTION: run 'just setup' (or ./scripts/setup.sh without just) first; 'just setup-check' verifies it."
  exit 0
fi

mkdir -p .dev || {
  echo "[llmlint] Could not create $ROOT/.dev for the background setup; make the checkout writable, then run 'just setup'." >&2
  exit 1
}
launcher="nohup"
command -v setsid >/dev/null 2>&1 && launcher="setsid"
"$launcher" bash scripts/session-setup.sh --provision >/dev/null 2>&1 </dev/null &
if $ready; then
  echo "[llmlint] Installing the released llmlint in the background (log: $LOG)."
else
  echo "[llmlint] Dev environment not ready (${REASON}); provisioning in the background (log: $LOG), then the released llmlint. Check with 'just setup-check'."
fi
