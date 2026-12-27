#!/usr/bin/env bash
# Ask an installed llmlint-ui what a person does: its version, its page and its API.
#
#   bash .github/scripts/smoke-ui.sh VERSION [PROGRAM]
#
# release.yml's verify-ui-* jobs run it over the published crate and wheel, and
# llmlint-ui/tests/packaging over the wheel it builds. PROGRAM defaults to the one on PATH.
# It reads a history of its own, so nothing of the host's is asked for.
set -euo pipefail

fail() {
  echo "::error::smoke-ui: $1" >&2
  exit 1
}
[ "$#" -ge 1 ] || fail "usage: bash .github/scripts/smoke-ui.sh VERSION [PROGRAM]"
version="$1" program="${2:-llmlint-ui}"
command -v jq >/dev/null || fail "jq is not on PATH; install it, since the answers are read with it"

said="$("$program" --version)" || fail "$program --version failed; check that it is installed"
[ "$said" = "llmlint-ui $version" ] || fail "$program says '$said', not 'llmlint-ui $version'; install that version"

work="$(mktemp -d "${TMPDIR:-/tmp}/llmlint-smoke-ui.XXXXXX")" || fail "mktemp failed; check that TMPDIR is writable"
"$program" serve --bind 127.0.0.1:0 --dir "$work/history" --no-discovery >"$work/said" 2>"$work/errors" &
server=$!
trap 'kill "$server" 2>/dev/null || true; wait "$server" 2>/dev/null || true; rm -rf "$work"' EXIT
for ((tries = 0; tries < 100; tries++)); do
  if [ -s "$work/said" ] || ! kill -0 "$server" 2>/dev/null; then break; fi
  sleep 0.1
done
url="$(sed -n 's|^llmlint-ui: \(http://[^/]*\)/.*|\1|p' "$work/said")"
if [ -z "$url" ]; then
  kill -0 "$server" 2>/dev/null && state="is still starting" || state="has ended"
  fail "it $state and printed no address within 10 s; it said '$(cat "$work/errors")': run \`$program serve --bind 127.0.0.1:0\` by hand to see why it does not start"
fi

ask() { curl -q --silent --show-error --fail --noproxy '*' --max-time 40 "$url$1"; }
ask / >"$work/page" || fail "its page was not served (curl's message above); see what \`$program serve\` prints"
grep -q '<title>llmlint</title>' "$work/page" || fail "it was built without its page; build ui-explorer before it"
script="$(sed -n 's|.*src="\(/assets/[^"]*\.js\)".*|\1|p' "$work/page")"
[ -n "$script" ] || fail "its page names no script; ui-explorer's build wrote no whole page, so build it again before the program"
ask "$script" >"$work/script" || fail "its page names $script, which it does not serve; build.rs left it out, so rebuild the program after the page"
[ -s "$work/script" ] || fail "it serves $script empty; build ui-explorer again, then the program"
ask /api/runs >"$work/runs" || fail "its API did not answer (curl's message above); see what \`$program serve\` prints"
jq -e '.rows == []' "$work/runs" >/dev/null || fail "a new history listed something other than no runs: $(head -c 200 "$work/runs"); compare it with \`llmlint history runs --dir DIR --format json\` over an empty DIR"
ask /api/links >"$work/links" || fail "/api/links did not answer (curl's message above); see what \`$program serve\` prints"
links="$(jq -er '.state | select(. == "ready" or . == "pending" or . == "unavailable")' "$work/links")" \
  || fail "/api/links gave no state there is: $(head -c 200 "$work/links"); install an llmlint-ui of version $version again"
echo "smoke test passed for $said: links $links"
