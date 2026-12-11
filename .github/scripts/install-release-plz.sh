#!/usr/bin/env bash
# Install the release-plz release-plz.yml pins (RELEASE_PLZ_VERSION; the
# ci-workflows journeys hold VERSION below equal to it) under
# .dev/release-plz-<version>/, checked against its pinned SHA-256, and print the
# binary's path on stdout. `just bootstrap` runs it so the ci-workflows
# release-plz journeys run the real release-plz offline. Idempotent: an
# install at the pin is reused. Needs network the first time.
#
# Exit status: 0 installed (or a host with no pinned build, which it names on
# stderr and skips: the journeys then fail naming this script); 1 a failed
# download, a checksum mismatch or an unwritable .dev/.
set -euo pipefail

readonly VERSION="0.3.158"

fail() {
  echo "install-release-plz: $1" >&2
  exit 1
}

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)" \
  || fail "cannot resolve the repository root; run it by its path from a readable checkout"
dir="$root/.dev/release-plz-$VERSION"
if [ -x "$dir/release-plz" ]; then
  printf '%s\n' "$dir/release-plz"
  exit 0
fi

host="$(uname -s)-$(uname -m)" || fail "uname could not name this host"
case "$host" in
  Linux-x86_64) target=x86_64-unknown-linux-gnu sum=eb1a51fd41dbbef60cb1fc279aa191f849fca748b8389f6de4a418937234e665 ;;
  Linux-aarch64 | Linux-arm64) target=aarch64-unknown-linux-gnu sum=dc921d451703015c879e3898bc9735db57487654cee4111635e9d82e7871b940 ;;
  Darwin-arm64) target=aarch64-apple-darwin sum=6f56ddaf3c6c2d658348af4a08b3cfc7b732e1f6cc11d32ba08a35cde70155ca ;;
  *)
    echo "install-release-plz: no pinned release-plz build for $host; skipped (the release-plz journeys need Linux or Apple Silicon)" >&2
    exit 0
    ;;
esac

tmp="$(mktemp -d "${TMPDIR:-/tmp}/release-plz.XXXXXX")" || fail "mktemp failed; check that TMPDIR is writable"
trap 'rm -rf "$tmp"' EXIT
url="https://github.com/release-plz/release-plz/releases/download/release-plz-v$VERSION/release-plz-$target.tar.gz"
curl -fsSL --retry 2 -o "$tmp/release-plz.tar.gz" "$url" \
  || fail "could not download $url (curl's message above); check the network and re-run just bootstrap"
if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$tmp/release-plz.tar.gz")"
else
  actual="$(shasum -a 256 "$tmp/release-plz.tar.gz")"
fi
[ "${actual%% *}" = "$sum" ] \
  || fail "$url has SHA-256 ${actual%% *}, not the pinned $sum; nothing was installed"
tar -xzf "$tmp/release-plz.tar.gz" -C "$tmp" release-plz \
  || fail "could not unpack release-plz from $url (tar's message above)"
{ mkdir -p "$dir" && mv "$tmp/release-plz" "$dir/release-plz"; } \
  || fail "could not install into $dir; make .dev/ writable and re-run just bootstrap"
printf '%s\n' "$dir/release-plz"
