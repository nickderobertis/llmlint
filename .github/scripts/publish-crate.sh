#!/usr/bin/env bash
# release.yml's crate publish: publish this checkout's llmlint to crates.io
# unless the registry already holds its version, so re-running a release that
# already published succeeds without publishing twice. Only "already there" is
# skipped; any other registry answer, or a failed `cargo publish`, fails the job.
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

# The [package] version: the root manifest's first `version = "…"` line.
version="$(sed -n '/^version = "/{s/^version = "\([^"]*\)"$/\1/p;q;}' Cargo.toml)" \
  || fail "cannot read ./Cargo.toml (above); run this from the repository root"
# A semver version, before it becomes part of the registry URL.
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]] \
  || fail "./Cargo.toml's package version '$version' is not a semver version; fix the manifest, then re-run the job"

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
