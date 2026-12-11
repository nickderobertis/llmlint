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
# the one installer for it. A lock file, .dev/provision.lock, keeps two sessions
# started together from provisioning twice. It always names a live process or
# none: the hook creates it holding its own pid and returns only once the job
# has replaced that with the job's, so a launch that fails, or a hook or job
# that dies, leaves a pid that is gone and the next hook replaces the lock. It
# is created with bash's own noclobber (open with O_EXCL), so exactly one
# creator succeeds whatever the platform: `flock` does not ship with macOS, and
# `mkdir` is no lock where it is uutils' (Ubuntu 26.04), which reports success
# when it loses the race to create a directory. Its log is .dev/setup.log.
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
readonly RECLAIM=.dev/provision.lock.reclaim

fail() {
  echo "session-setup: $*" >&2
  exit 1
}

# Take $LOCK, holding this hook's pid, for the job it is about to launch.
# Returns 1 when a live process holds it, or its creator has not written a pid
# yet; a lock whose holder is gone is replaced. Any other filesystem failure
# stops the hook with its cause.
take_lock() {
  local holder why
  why="$({
    set -C
    echo "$$" >"$LOCK"
  } 2>&1)" && return 0
  [ -e "$LOCK" ] || fail "cannot create $LOCK ($why); make $ROOT/.dev writable, then start a new session"
  holder="$(cat "$LOCK")" || fail "cannot read $LOCK (above); delete it, then start a new session"
  [ -n "$holder" ] || return 1
  case "$holder" in
    *[!0-9]* | 0*) fail "$LOCK holds '$holder', not a process id; delete it, then start a new session" ;;
  esac
  kill -0 "$holder" 2>/dev/null && return 1
  replace_stale_lock "$holder"
}

# Replace $LOCK, which named the dead pid $1, under $RECLAIM: two hooks that
# both read that pid must not each remove it, or the second would remove the
# lock the first just took. A hook that meets a live $RECLAIM leaves the lock
# to its holder.
replace_stale_lock() {
  local why holder took=1
  if ! why="$({
    set -C
    echo "$$" >"$RECLAIM"
  } 2>&1)"; then
    [ -e "$RECLAIM" ] || fail "cannot create $RECLAIM ($why); make $ROOT/.dev writable, then start a new session"
    holder="$(cat "$RECLAIM" 2>/dev/null)" || holder=
    if [ -n "$holder" ] && ! kill -0 "$holder" 2>/dev/null; then
      fail "$RECLAIM was left by a hook that died replacing $LOCK; delete both, then start a new session"
    fi
    return 1
  fi
  if [ "$(cat "$LOCK" 2>/dev/null)" = "$1" ] && ! rm -f "$LOCK"; then
    rm -f "$RECLAIM"
    fail "cannot remove the stale lock $LOCK; delete it, then start a new session"
  fi
  ({
    set -C
    echo "$$" >"$LOCK"
  }) 2>/dev/null && took=0
  rm -f "$RECLAIM"
  return "$took"
}

# The detached job, launched only by the hook that took $LOCK for it.
provision() {
  trap 'rm -f "$LOCK"' EXIT
  echo "$$" >"$LOCK" || fail "cannot write its pid to $LOCK; make $ROOT/.dev writable, then start a new session"
  exec >"$LOG" 2>&1 || fail "cannot write $LOG; make $ROOT/.dev writable, then run: just setup"
  if ! _check_ready; then
    bash scripts/setup.sh || fail "scripts/setup.sh failed (above), so llmlint was not installed; fix it and run: just setup"
    # setup.sh's PATH dies with it; pick up a just it installed into $LOCAL_BIN.
    _load_tool_env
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

# The job opens its log with its output detached, so check here, where a
# failure can still be reported, that it is writable.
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
# A job already provisioning for another session covers this one too.
if take_lock; then
  # Appended, so a launcher's reason for failing to start stays in the log the
  # job replaces once it runs.
  "$launcher" bash scripts/session-setup.sh --provision >>"$LOG" 2>&1 </dev/null &
  job=$!
  # Hand the lock over: the job replaces this hook's pid with its own first.
  while [ "$(cat "$LOCK" 2>/dev/null)" = "$$" ]; do
    if ! kill -0 "$job" 2>/dev/null && [ "$(cat "$LOCK" 2>/dev/null)" = "$$" ]; then
      rm -f "$LOCK"
      echo "[llmlint] The background setup did not start (its reason, if any, is in $LOG); run 'just setup' instead." >&2
      exit 1
    fi
    sleep 0.1
  done
fi
if $ready; then
  echo "[llmlint] Installing the released llmlint in the background (log: $LOG)."
else
  echo "[llmlint] Dev environment not ready (${REASON}); provisioning in the background (log: $LOG), then the released llmlint. Check with 'just setup-check'."
fi
