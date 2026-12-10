#!/usr/bin/env bash
# release.yml's crate publish: publish this checkout's llmlint to crates.io
# unless the registry already holds its version, so re-running a release that
# already published succeeds without publishing twice.
#
# It asks the registry for exactly this version first: 200 means it is already
# published (nothing to do), 404 means it is not (publish it). Any other answer,
# or a failed `cargo publish`, fails the job: only "already there" is skipped.
#
# CRATES_IO_URL replaces the registry origin (default https://crates.io) so the
# ci-workflows journeys can point the real step at a stand-in registry. It must be
# a bare http(s)://host[:port] origin. CARGO_REGISTRY_TOKEN comes from the
# workflow's secret, read by cargo itself.
set -euo pipefail

fail() {
  echo "::error::publish-crate: $*" >&2
  exit 1
}

base="${CRATES_IO_URL:-https://crates.io}"
[[ $base =~ ^https?://[A-Za-z0-9.-]+(:[0-9]+)?/?$ ]] \
  || fail "CRATES_IO_URL '$base' is not a bare http(s)://host[:port] origin; fix or unset it"

# The [package] version, the first `version = "…"` line of the root manifest.
version="$(sed -n 's/^version = "\([^"]*\)"$/\1/p' Cargo.toml | head -n1)"
[ -n "$version" ] || fail "no package version in ./Cargo.toml; run this from the repository root"

url="${base%/}/api/v1/crates/llmlint/$version"
# A file, not /dev/null: curl rewinds its output to retry, which /dev/null refuses.
body="$(mktemp)" || fail "mktemp failed; check that TMPDIR is writable"
trap 'rm -f "$body"' EXIT
status="$(curl -q --silent --show-error --location --retry 2 --retry-delay 2 \
  --connect-timeout 10 --max-time 30 \
  --user-agent "llmlint-release (https://github.com/nickderobertis/llmlint)" \
  --output "$body" --write-out '%{http_code}' "$url")" \
  || fail "could not read $url (curl's message above); re-run the job once the registry answers"

case "$status" in
  200)
    echo "llmlint $version is already on crates.io; nothing to publish."
    ;;
  404)
    cargo publish --locked || fail "cargo publish of llmlint $version failed (above); fix it and re-run the job"
    ;;
  *)
    fail "$url answered HTTP $status; re-run the job once the registry answers 200 or 404"
    ;;
esac
