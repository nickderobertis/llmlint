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
# The detached job runs `scripts/setup.sh`, which ensures `just` and the
# toolchain, and only then hands the *released* llmlint to `just setup-llmlint`,
# the one installer for it. A lock directory under .dev/ (mkdir is atomic on every
# platform, where `flock` does not ship with macOS) keeps two sessions started
# together from provisioning twice. Its log is .dev/setup.log.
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

fail() {
  echo "session-setup: $*" >&2
  exit 1
}

# Take $LOCK for the life of this shell. Returns 1 when a live process holds
# it; a holder that died without releasing it (its pid is gone) is replaced.
# Any other filesystem failure stops the job with its cause.
take_lock() {
  local holder why
  if ! why="$(mkdir "$LOCK" 2>&1)"; then
    [ -d "$LOCK" ] || fail "cannot create $LOCK ($why); make $ROOT/.dev writable, then start a new session"
    # No pid yet means the holder is between its mkdir and its write: held.
    [ -e "$LOCK/pid" ] || return 1
    holder="$(cat "$LOCK/pid")" || fail "cannot read $LOCK/pid (above); delete $LOCK, then start a new session"
    case "$holder" in
      '' | *[!0-9]* | 0) fail "$LOCK/pid holds '$holder', not a process id; delete $LOCK, then start a new session" ;;
    esac
    if kill -0 "$holder" 2>/dev/null; then
      return 1
    fi
    rm -rf "$LOCK" || fail "cannot remove the stale lock $LOCK; delete it, then start a new session"
    if ! why="$(mkdir "$LOCK" 2>&1)"; then
      # Another job replaced the stale lock first; anything else is a fault.
      [ -d "$LOCK" ] && return 1
      fail "cannot create $LOCK ($why); make $ROOT/.dev writable, then start a new session"
    fi
  fi
  trap 'rm -rf "$LOCK"' EXIT
  echo "$$" >"$LOCK/pid" || fail "cannot write $LOCK/pid; make $ROOT/.dev writable, then start a new session"
}

provision() {
  take_lock || exit 0
  # Only the job holding the lock writes the log, so a second session's job,
  # which stops here, cannot truncate it.
  exec >"$LOG" 2>&1 || fail "cannot write $LOG; make $ROOT/.dev writable, then run: just setup"
  if ! _check_ready; then
    bash scripts/setup.sh || fail "scripts/setup.sh failed (above), so llmlint was not installed; fix it and run: just setup"
  fi
  if ! command -v llmlint >/dev/null 2>&1; then
    just setup-llmlint || fail "just setup-llmlint failed (above); fix it and run: just setup-llmlint"
  fi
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

# The job opens its log only once it holds the lock, with its output detached,
# so check here, where a failure can still be reported, that it is writable.
if ! { mkdir -p .dev && : >>"$LOG"; }; then
  echo "[llmlint] Cannot write $ROOT/$LOG for the background setup; make the checkout writable, then run 'just setup'." >&2
  exit 1
fi
launcher="nohup"
command -v setsid >/dev/null 2>&1 && launcher="setsid"
command -v "$launcher" >/dev/null 2>&1 || {
  echo "[llmlint] Neither setsid nor nohup is on PATH to start the background setup; run 'just setup' instead." >&2
  exit 1
}
# Appended, so a job already running keeps its log; the job that takes the lock
# replaces it, so a launcher's reason for failing to start stays there.
"$launcher" bash scripts/session-setup.sh --provision >>"$LOG" 2>&1 </dev/null &
if $ready; then
  echo "[llmlint] Installing the released llmlint in the background (log: $LOG)."
else
  echo "[llmlint] Dev environment not ready (${REASON}); provisioning in the background (log: $LOG), then the released llmlint. Check with 'just setup-check'."
fi
