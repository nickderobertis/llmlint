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
# the one installer for it. The job, not the hook, takes .dev/provision.lock, so
# a launch that fails leaves no lock. The lock is a hard link to a file that
# already holds the job's pid, so it is never seen empty, and the job holds it
# only if it is then the same file (`-ef`), whatever `ln` reported. A lock whose
# holder is gone is renamed aside before it is judged, so a job can never delete
# a lock another job has just taken: it puts that one back. Neither `flock` (not
# shipped with macOS) nor `mkdir` (uutils' reports success when it loses the
# race) is used. Its log is .dev/setup.log.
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
readonly MINE=".dev/provision.$$.pid"
readonly STALE=".dev/provision.$$.stale"
# The job exits 3 when it stops after taking the lock (its log says why), so the
# hook can tell that from a job that never started.
FAILED=1

fail() {
  echo "session-setup: $*" >&2
  exit "$FAILED"
}

# Set HOLDER to the pid in $LOCK, or to nothing when there is no lock. A read
# that fails while the lock exists is retried: a job may have linked it between
# the read and the check.
read_holder() {
  local out
  HOLDER=
  for _ in 1 2 3; do
    if out="$(cat -- "$LOCK" 2>&1)"; then
      case "$out" in
        '' | *[!0-9]* | 0*) fail "$LOCK holds '$out', not a process id; delete it, then start a new session" ;;
      esac
      HOLDER="$out"
      return 0
    fi
    [ -e "$LOCK" ] || return 0
  done
  fail "cannot read $LOCK ($out); delete it, then start a new session"
}

held_by_a_live_process() {
  read_holder
  [ -n "$HOLDER" ] && kill -0 "$HOLDER" 2>/dev/null
}

# Take $LOCK for this job, or exit 0 when a live process holds it.
take_lock() {
  local why stale moved
  echo "$$" >"$MINE" || fail "cannot write $MINE; make $ROOT/.dev writable, then run: just setup"
  for _ in 1 2 3; do
    # ln's status is not trusted: the lock is this job's only if it is $MINE.
    why="$(ln -- "$MINE" "$LOCK" 2>&1)" || :
    if [ "$LOCK" -ef "$MINE" ]; then
      return 0
    fi
    read_holder
    [ -n "$HOLDER" ] || continue
    if kill -0 "$HOLDER" 2>/dev/null; then
      exit 0
    fi
    stale="$HOLDER"
    # Only one job can rename the lock away; another that read the same dead
    # pid finds it gone, or finds the lock a live job took since.
    why="$(mv -- "$LOCK" "$STALE" 2>&1)" || continue
    moved="$(cat -- "$STALE")"
    if [ "$moved" != "$stale" ]; then
      mv -- "$STALE" "$LOCK"
      exit 0
    fi
    rm -- "$STALE"
  done
  fail "cannot take $LOCK ($why); delete it, then run: just setup"
}

# The detached job.
provision() {
  trap 'rm -f -- "$MINE" "$STALE"' EXIT
  take_lock
  trap 'rm -f -- "$MINE" "$STALE" "$LOCK"' EXIT
  FAILED=3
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
if ! held_by_a_live_process; then
  # Appended, so a launcher's reason for failing to start stays in the log.
  "$launcher" bash scripts/session-setup.sh --provision >>"$LOG" 2>&1 </dev/null &
  job=$!
  # Return once this job holds the lock or has exited, so no job of this hook
  # is still deciding whether to provision.
  while kill -0 "$job" 2>/dev/null; do
    read_holder
    [ "$HOLDER" != "$job" ] || break
    sleep 0.1
  done
  if ! kill -0 "$job" 2>/dev/null; then
    status=0
    wait "$job" || status=$?
    if [ "$status" != 0 ] && [ "$status" != 3 ]; then
      echo "[llmlint] The background setup did not start (its reason is in $LOG); run 'just setup' instead." >&2
      exit 1
    fi
  fi
fi
if $ready; then
  echo "[llmlint] Installing the released llmlint in the background (log: $LOG)."
else
  echo "[llmlint] Dev environment not ready (${REASON}); provisioning in the background (log: $LOG), then the released llmlint. Check with 'just setup-check'."
fi
