#!/usr/bin/env bash
# llmlint: ignore-file[budgets_scoped_to_minimal_tree] the measurement stays beside the offline journeys that hold it: moving it into budget/ would let unrelated coverage or shell-tooling edits select the budget and its two builds (AGENTS.md, Stack and composition; budgets.yaml carries the same exemption)
# The measurement behind pool-maintenance/budget/budgets.yaml's
# llmlint-pool-maintenance-seconds: how long one steady-state pass of the
# declared pool maintenance (maintain.sh, which onevcs.toml names) takes.
# `onebudgetspec check` runs it with ONEBUDGETSPEC_RESULT set, and the figure is the pruner's own report of the
# timed pass, (d) below; this script never times or judges anything itself.
#
#   (a) one declared pass clears any backlog, after the ordinary build (the
#       gate's `cargo test --no-run`, the build nextest runs), so the backlog
#       includes whatever that build supersedes. Its report goes to a scratch
#       file and reaches the result only as evidence in the detail, never the
#       figure. The ordinary build then runs again, restoring whatever the pass
#       took from it, and every entry left is given one current mtime, as in a
#       slot that has just built. Without that, a build cache older than the
#       2-day window (CI restores one) keeps losing pieces of the ordinary build:
#       a fresh build rewrites nothing, and past the window the pruner keeps only
#       a unit's newest build, counting a crate's library, its build script and
#       that script's output, or two versions of one crate, as builds of one unit.
#   (b) the workspace's test targets, built that way under a per-package profile
#       override for every workspace member (`debug = 0`, against the `debug = 1`
#       .cargo/config.toml sets), which gives this repository's own crates new
#       metadata hashes. Every entry that build created is backdated past the
#       2-day window, standing in for one run's builds since superseded.
#   (c) the ordinary build, so each unit's newest build is the ordinary one.
#   (d) one declared pass, timed by the pruner, which removes (b)'s builds.
#
# It then holds the pass to that: it removed something, everything it removed
# is an entry (b) created, and every other entry is still there, whether of a
# unit (b) built, where it is the newest build, or of one (b) never built, which
# nothing superseded. The entry lists are left in
# target/pool-maintenance-measure/ for inspection.
#
# The pass builds the workspace twice, so it runs only in the
# pool-maintenance-budget project's budgets-host target, which `check` reaches
# only when that project is affected: its inputs are only what moves this figure
# (pool-maintenance/*.sh, its budget, onevcs.toml and the build configuration).
#
# Exit status: 0 measured; 1 a step failed, or the pass removed nothing at all,
# a build still the newest of its unit or one nothing superseded (the message
# says which); 2 not run by onebudgetspec.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)" \
  || {
    echo "measure: cannot resolve the repository root from ${BASH_SOURCE[0]}; run it from an intact checkout." >&2
    exit 1
  }
readonly ROOT

fail() {
  echo "measure: $*" >&2
  exit 1
}

if [ -z "${ONEBUDGETSPEC_RESULT:-}" ]; then
  echo "measure: ONEBUDGETSPEC_RESULT is not set; run it through onebudgetspec: just budgets-host" >&2
  exit 2
fi
readonly RESULT="$ONEBUDGETSPEC_RESULT"

for tool in cargo jq cargo-prune-superseded; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool not found on PATH; run just bootstrap (just setup on a bare machine)."
done
cd "$ROOT" || fail "cannot enter $ROOT; run it from an intact checkout whose directories you can read and enter."
# bash 3.2 (macOS) exits under set -e at a failed `.` before any `||` runs, so the
# file is tested readable first.
unreadable_pins="cannot read pool-maintenance/pins.sh; restore it from git."
[ -r "$ROOT/pool-maintenance/pins.sh" ] || fail "$unreadable_pins"
# shellcheck source=pool-maintenance/pins.sh
. "$ROOT/pool-maintenance/pins.sh" || fail "$unreadable_pins"
want="$PRUNE_SUPERSEDED_VERSION"
have="$(cargo-prune-superseded --version 2>/dev/null || true)"
[ "$have" = "cargo-prune-superseded $want" ] \
  || fail "$(command -v cargo-prune-superseded) is '${have:-<unknown version>}', but pool-maintenance/pins.sh pins $want; run just bootstrap."
read -r -a targets <<<"$POOL_MAINTENANCE_TARGETS"
[ "${#targets[@]}" -gt 0 ] || fail "pool-maintenance/pins.sh's POOL_MAINTENANCE_TARGETS names no target dir; restore it from git."

# The builds must land where the declared recipe prunes, and build under the
# profile .cargo/config.toml declares, whatever the caller's environment says: a
# CARGO_PROFILE_* override (CI's Rust setup sets CARGO_PROFILE_DEV_DEBUG=0) would
# make the ordinary build the alternative one, so (b) would supersede nothing.
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR
while IFS= read -r var; do
  unset "$var"
done < <(compgen -e | grep '^CARGO_PROFILE_' || true)

readonly WORK="${targets[0]}/pool-maintenance-measure"
{ rm -rf "$WORK" && mkdir -p "$WORK"; } \
  || fail "cannot reset the scratch directory $WORK; check its permissions and free space (df -h), then re-run just budgets-host."

# Every build entry the pruner judges, one path per line, sorted: the top-level
# entries of deps/, .fingerprint/, build/ and incremental/ in every profile
# directory (one holding .fingerprint/) under each target dir.
entries() {
  local target profile kind
  for target in "${targets[@]}"; do
    [ -d "$target" ] || continue
    find "$target" -type d -name .fingerprint -prune -print | while IFS= read -r profile; do
      profile="${profile%/.fingerprint}"
      for kind in deps .fingerprint build incremental; do
        if [ -d "$profile/$kind" ]; then
          find "$profile/$kind" -mindepth 1 -maxdepth 1
        fi
      done
    done
  done | LC_ALL=C sort
}

# entries, into the list file $1.
list_entries() {
  entries >"$1" || fail "cannot list the build entries under ${targets[*]} into $1; check their permissions, then re-run just budgets-host."
}

# The entries in list $2 but not $3 (comm -23), or in $3 but not $2 (comm -13,
# $1 = -13), into the list file $4.
compare() {
  LC_ALL=C comm "$1" "$2" "$3" >"$4" || fail "cannot compare the entry lists $2 and $3 into $4; check $WORK, then re-run just budgets-host."
}

# Each entry read, one per line, as its unit: container/name, the entry's path
# below its profile directory, ending before the build's hash: the first dash
# followed by the hash and then a dot or the end of the name
# (target/debug/deps/libdemo-0123456789abcdef.rlib is deps/libdemo). Whatever
# follows the hash's dot may hold dashes of its own, as a codegen unit's file
# does (deps/it-0123456789abcdef.it.fedcba9876543210-cgu.0.rcgu.o is deps/it).
unit_names() {
  sed -e 's|.*/\([^/]*/[^/]*\)$|\1|' -e 's/-[0-9a-z][0-9a-z]*\(\.[^/]*\)\{0,1\}$//'
}

# The entries in list $1 whose unit has an entry in list $2, into the list file
# $3, and the rest into the list file $4.
split_by_unit() {
  {
    unit_names <"$2" >"$3.units" \
      && unit_names <"$1" >"$3.entry-units" \
      && paste "$3.entry-units" "$1" \
      | LC_ALL=C awk -F '\t' -v built="$3" -v other="$4" '
          NR == FNR { units[$0] = 1; next }
          { print $2 >(($1 in units) ? built : other) }
        ' "$3.units" - \
      && touch "$3" "$4" \
      && rm -f "$3.units" "$3.entry-units"
  } || fail "cannot split the entries of $1 by the units of $2 into $3 and $4; check $WORK, then re-run just budgets-host."
}

# The pruner's `builds removed: N` from a result file.
builds_removed() {
  jq -r '.detail' "$1" | sed -n 's/.*builds removed: \([0-9][0-9]*\).*/\1/p'
}

# (a) The ordinary build, then the backlog pass, its report kept apart from the
# figure.
cargo test --workspace --locked --no-run >&2 || fail "the ordinary build failed (above); fix the build, then re-run."
ONEBUDGETSPEC_RESULT="$WORK/backlog.json" bash "$ROOT/pool-maintenance/maintain.sh" >&2 \
  || fail "the untimed backlog pass (pool-maintenance/maintain.sh) failed (above); fix what the pruner names, then re-run just budgets-host."
[ -s "$WORK/backlog.json" ] || fail "the backlog pass wrote no report to $WORK/backlog.json; check the pruner's output above."
unreadable_backlog="cannot read the backlog pass's report in $WORK/backlog.json as JSON (jq's error above); check the pruner's output above, then re-run just budgets-host."
backlog_seconds="$(jq -r '.value' "$WORK/backlog.json")" || fail "$unreadable_backlog"
backlog_removed="$(builds_removed "$WORK/backlog.json")" || fail "$unreadable_backlog"
# The ordinary build again, restoring what the pass took from it, then every
# entry left at one current mtime: one time for all, so no output is newer than
# another and the builds below find each other fresh.
cargo test --workspace --locked --no-run >&2 || fail "the ordinary build failed (above); fix the build, then re-run."
list_entries "$WORK/after-backlog.txt"
now="$(date +%Y%m%d%H%M.%S)" || fail "date cannot give the current time; check the host's clock and date(1)."
# shellcheck disable=SC2016 # the single quotes are deliberate: the inner sh expands its own arguments
tr '\n' '\0' <"$WORK/after-backlog.txt" | xargs -0 sh -c 'time="$1"; shift; find "$@" -exec touch -h -t "$time" {} +' sh "$now" \
  || fail "cannot refresh the build entries (listed in $WORK/after-backlog.txt); check their permissions, then re-run just budgets-host."

# (b) The alternative build, then every entry it created backdated.
members="$(cargo metadata --format-version 1 --no-deps --locked | jq -r '.packages[].name')" \
  || fail "cargo metadata failed (above); fix the workspace manifest, then re-run just budgets-host."
overrides=()
while IFS= read -r member; do
  [ -z "$member" ] || overrides+=(--config "profile.dev.package.\"$member\".debug = 0")
done <<<"$members"
[ "${#overrides[@]}" -gt 0 ] || fail "cargo metadata listed no workspace member to rebuild."
list_entries "$WORK/before-alternative.txt"
cargo test --workspace --locked --no-run "${overrides[@]}" >&2 \
  || fail "the alternative build failed (above); fix the build, then re-run."
list_entries "$WORK/after-alternative.txt"
compare -13 "$WORK/before-alternative.txt" "$WORK/after-alternative.txt" "$WORK/alternative.txt"
[ -s "$WORK/alternative.txt" ] \
  || fail "the alternative build created no entry, so it gave no crate a new metadata hash; nothing would be superseded."
tr '\n' '\0' <"$WORK/alternative.txt" | xargs -0 sh -c 'find "$@" -exec touch -h -t 200001010000 {} +' sh \
  || fail "cannot backdate the alternative build's entries (listed in $WORK/alternative.txt); check their permissions, then re-run just budgets-host."

# (c) The ordinary build again, now the newest of every unit.
cargo test --workspace --locked --no-run >&2 || fail "the ordinary build failed (above); fix the build, then re-run."
list_entries "$WORK/before-pass.txt"
compare -23 "$WORK/before-pass.txt" "$WORK/alternative.txt" "$WORK/ordinary.txt"

# (d) The timed pass: the pruner reports the figure to onebudgetspec itself.
bash "$ROOT/pool-maintenance/maintain.sh" >&2 \
  || fail "the timed pass (pool-maintenance/maintain.sh) failed (above); fix what the pruner names, then re-run just budgets-host."
list_entries "$WORK/after-pass.txt"
compare -23 "$WORK/before-pass.txt" "$WORK/after-pass.txt" "$WORK/removed.txt"
compare -23 "$WORK/removed.txt" "$WORK/alternative.txt" "$WORK/removed-not-alternative.txt"
split_by_unit "$WORK/removed-not-alternative.txt" "$WORK/alternative.txt" "$WORK/newest-lost.txt" "$WORK/unsuperseded-lost.txt"

removed="$(builds_removed "$RESULT")" \
  || fail "cannot read the timed pass's report in $RESULT as JSON (jq's error above); check the pruner's output above, then re-run just budgets-host."
[ "${removed:-0}" -gt 0 ] \
  || fail "the timed pass removed no build, so it measured no superseded build; see $WORK/alternative.txt."
[ -s "$WORK/removed.txt" ] \
  || fail "the timed pass reported $removed build(s) removed but no entry is gone, so it measured no superseded build; see $WORK/alternative.txt."
[ ! -s "$WORK/newest-lost.txt" ] \
  || fail "the timed pass removed entries still the newest of their unit, the ordinary builds that superseded the alternative build's: $WORK/newest-lost.txt."
[ ! -s "$WORK/unsuperseded-lost.txt" ] \
  || fail "the timed pass removed entries nothing superseded, of units the alternative build never built: $WORK/unsuperseded-lost.txt."

count() { grep -c . "$1" || true; }
evidence="untimed backlog pass (evidence, not the figure): $backlog_seconds s, builds removed: ${backlog_removed:-0}"
evidence="$evidence; entries removed: $(count "$WORK/removed.txt"), all of the alternative build's $(count "$WORK/alternative.txt")"
evidence="$evidence; ordinary entries retained: all $(count "$WORK/ordinary.txt")"
report="$(jq -c --arg evidence "$evidence" '.detail += "; " + $evidence' "$RESULT")" \
  || fail "cannot read the timed pass's report in $RESULT as JSON (jq's error above); check the pruner's output above, then re-run just budgets-host."
printf '%s\n' "$report" >"$RESULT" \
  || fail "cannot write the report back to $RESULT; check its permissions and free space (df -h), then re-run just budgets-host."
echo "measure: $(jq -r '.value' "$RESULT") s; $(jq -r '.detail' "$RESULT"); lists in $WORK" >&2
