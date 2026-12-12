#!/usr/bin/env bash
# Install the release-plz release-plz.yml pins (RELEASE_PLZ_VERSION; the
# release-plz project's journeys hold VERSION below to it) under
# .dev/release-plz-<version>/, checked against its pinned SHA-256, and print
# the binary's path. `just bootstrap` runs it so the release-plz journeys run
# the real release-plz offline; an install at the pin is reused. A host with
# no pinned build exits 3, which `just bootstrap` accepts; any other failure
# exits 1 after the failing command's own message.
set -euo pipefail

readonly VERSION="0.3.158"
trap 'echo "install-release-plz: failed (above); nothing was installed: fix that and re-run just bootstrap" >&2; exit 1' ERR

dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/.dev/release-plz-$VERSION"
if [ ! -x "$dir/release-plz" ]; then
  os="$(uname -s)"
  arch="$(uname -m)"
  host="$os-$arch"
  case "$host" in
    Linux-x86_64) target=x86_64-unknown-linux-gnu sum=eb1a51fd41dbbef60cb1fc279aa191f849fca748b8389f6de4a418937234e665 ;;
    Linux-aarch64) target=aarch64-unknown-linux-gnu sum=dc921d451703015c879e3898bc9735db57487654cee4111635e9d82e7871b940 ;;
    Darwin-arm64) target=aarch64-apple-darwin sum=6f56ddaf3c6c2d658348af4a08b3cfc7b732e1f6cc11d32ba08a35cde70155ca ;;
    *)
      echo "install-release-plz: no pinned release-plz build for $host; the release-plz journeys run on Linux and Apple Silicon" >&2
      exit 3
      ;;
  esac
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  curl -fsSL --retry 2 -o "$tmp/release-plz.tar.gz" \
    "https://github.com/release-plz/release-plz/releases/download/release-plz-v$VERSION/release-plz-$target.tar.gz"
  actual="$(sha256sum "$tmp/release-plz.tar.gz" 2>/dev/null || shasum -a 256 "$tmp/release-plz.tar.gz")"
  if [ "${actual%% *}" != "$sum" ]; then
    echo "install-release-plz: the download has SHA-256 ${actual%% *}, not the pinned $sum; nothing was installed: re-run just bootstrap" >&2
    exit 1
  fi
  tar -xzf "$tmp/release-plz.tar.gz" -C "$tmp" release-plz
  mkdir -p "$dir"
  mv "$tmp/release-plz" "$dir/release-plz"
fi
printf '%s\n' "$dir/release-plz"
