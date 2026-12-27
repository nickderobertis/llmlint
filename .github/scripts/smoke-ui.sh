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

said="$("$program" --version)" || fail "$program --version failed; check that it is installed"
[ "$said" = "llmlint-ui $version" ] || fail "$program says '$said', not 'llmlint-ui $version'; install that version"

work="$(mktemp -d "${TMPDIR:-/tmp}/llmlint-smoke-ui.XXXXXX")" || fail "mktemp failed; check that TMPDIR is writable"
"$program" serve --bind 127.0.0.1:0 --dir "$work/history" --no-discovery >"$work/said" 2>"$work/errors" &
server=$!
trap 'kill "$server" 2>/dev/null || true; wait "$server" 2>/dev/null || true; rm -rf "$work"' EXIT
for _ in $(seq 1 100); do
  [ ! -s "$work/said" ] || break
  sleep 0.1
done
url="$(sed -n 's|^llmlint-ui: \(http://[^/]*\)/.*|\1|p' "$work/said")"
[ -n "$url" ] || fail "it printed no address within 10 s; it said: $(cat "$work/errors")"

ask() { curl -q --silent --show-error --fail --noproxy '*' --max-time 40 "$url$1"; }
ask / >"$work/page" || fail "its page was not served"
grep -q '<title>llmlint</title>' "$work/page" || fail "it was built without its page; build ui-explorer before it"
script="$(sed -n 's|.*src="\(/assets/[^"]*\.js\)".*|\1|p' "$work/page")"
[ -n "$script" ] && ask "$script" >"$work/script" && [ -s "$work/script" ] || fail "its page names a script that is not served"
ask /api/runs >"$work/runs" || fail "its API did not answer"
grep -q '"rows":\[\]' "$work/runs" || fail "an empty history answered $(head -c 200 "$work/runs")"
ask /api/links >"$work/links" || fail "its API did not say whether links can be made"
printf 'smoke test passed for %s: links %s\n' "$said" "$(sed -n 's/.*"state":"\([a-z]*\)".*/\1/p' "$work/links")"
