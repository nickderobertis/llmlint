#!/bin/sh
# llmlint-test installer.
#
# Detect the host platform, find the newest llmlint-test release, download its
# prebuilt archive, verify it against a trust root independent of where it was
# downloaded, and install `llmlint-test` onto your PATH:
#   curl -fsSL https://raw.githubusercontent.com/nickderobertis/llmlint/main/llmlint-test/install.sh | sh
#
# Pin a release or choose where it lands (flags win over the env vars):
#   curl -fsSL .../install.sh | sh -s -- --version llmlint-test-v0.1.0 --to ~/.local/bin
#
# llmlint-test is released apart from llmlint, in the same repository, and its
# releases are never the repository's "latest" (llmlint's scripts/install.sh
# installs that one). So this script reads the release list and takes the
# highest `llmlint-test-vX.Y.Z` tag itself. The archive holds llmlint-test
# alone: it runs llmlint and oneharness, which `pip install llmlint-cli`
# installs (llmlint-test/README.md, "Install").
#
# Verification works as scripts/install.sh's does, and never weakens silently:
#   1. Sigstore build provenance (preferred): with `cosign`, `sigstore` or `gh`
#      installed, the archive's `.sigstore.json` bundle is verified OFFLINE
#      against the keyless signature of this repository's
#      release-llmlint-test.yml workflow, which no mirror can forge.
#   2. SHA-256 from canonical GitHub (fallback, when no verifier is installed).
#      A checksum served by the archive's own mirror vouches for nothing, so it
#      is refused rather than trusted.
#
# Environment: LLMLINT_TEST_VERSION, LLMLINT_TEST_INSTALL_DIR,
# LLMLINT_TEST_RELEASE_BASE_URL (a mirror for the archive),
# LLMLINT_TEST_CHECKSUM_BASE_URL, LLMLINT_TEST_RELEASES_URL (the release list
# read to find the newest release), GITHUB_TOKEN (lifts the API rate limit).
#
# Covers Linux (x86_64, arm64), Apple Silicon macOS and Windows x86_64 under a
# POSIX shell (Git Bash / MSYS / WSL); elsewhere, `cargo install llmlint-test
# --locked` or `pip install llmlint-test-cli`.

# POSIX sh has no portable pipefail, so this script runs no pipelines: every
# command's exit status is checked on its own.
set -eu

REPO="nickderobertis/llmlint"
BIN="llmlint-test"
TAG_PREFIX="llmlint-test-v"
BIN_FILE="$BIN"
CANONICAL_BASE_URL="https://github.com/$REPO/releases/download"
RELEASES_URL_DEFAULT="https://api.github.com/repos/$REPO/releases?per_page=100"
OIDC_ISSUER="https://token.actions.githubusercontent.com"
PROVENANCE_IDENTITY_RE="^https://github.com/${REPO}/\\.github/workflows/release-llmlint-test\\.yml@"
PROVENANCE_TYPE="https://slsa.dev/provenance/v1"

say() { printf '%s\n' "$*" >&2; }
err() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}
have() { command -v "$1" >/dev/null 2>&1; }

usage() {
  cat >&2 <<EOF
Install the prebuilt llmlint-test binary.

Usage: install.sh [--version <tag>] [--to <dir>] [--base-url <url>]

  --version <tag>   Release to install, e.g. llmlint-test-v0.1.0 (default: the newest).
  --to <dir>        Install directory (default: ~/.local/bin).
  --base-url <url>  Download the archive from this mirror instead of GitHub.
  -h, --help        Show this help.

Environment: LLMLINT_TEST_VERSION, LLMLINT_TEST_INSTALL_DIR,
LLMLINT_TEST_RELEASE_BASE_URL, LLMLINT_TEST_CHECKSUM_BASE_URL,
LLMLINT_TEST_RELEASES_URL, GITHUB_TOKEN.
EOF
}

# The Rust target triple and archive extension release-llmlint-test.yml
# publishes for this host, the targets llmlint ships.
detect_target() {
  os="$(uname -s)" || err "uname could not name the operating system"
  arch="$(uname -m)" || err "uname could not name the architecture"
  case "$os" in
    Linux) os_part="unknown-linux-gnu" ext="tar.gz" ;;
    Darwin) os_part="apple-darwin" ext="tar.gz" ;;
    MINGW* | MSYS* | CYGWIN* | Windows_NT)
      os_part="pc-windows-msvc" ext="zip" BIN_FILE="${BIN}.exe"
      ;;
    *) err "unsupported operating system: $os; install with 'cargo install $BIN --locked'" ;;
  esac
  case "$arch" in
    x86_64 | amd64) arch_part="x86_64" ;;
    arm64 | aarch64) arch_part="aarch64" ;;
    *) err "unsupported architecture: $arch; install with 'cargo install $BIN --locked'" ;;
  esac
  # Under Rosetta an Apple Silicon shell says x86_64; the arm64 build runs there.
  if [ "$os_part" = "apple-darwin" ] && [ "$arch_part" = "x86_64" ] \
    && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = "1" ]; then
    arch_part="aarch64"
  fi
  if [ "$os_part" = "apple-darwin" ] && [ "$arch_part" = "x86_64" ]; then
    err "Intel macOS (x86_64) is not released; install with 'cargo install $BIN --locked'"
  fi
  if [ "$ext" = "zip" ] && [ "$arch_part" != "x86_64" ]; then
    err "no prebuilt Windows binary for $arch; install with 'cargo install $BIN --locked'"
  fi
  TARGET="${arch_part}-${os_part}"
  EXT="$ext"
}

api_get() {
  if [ -n "${GITHUB_TOKEN:-}" ] && [ "$DL" = "curl" ]; then
    curl -fsSL -H "Authorization: Bearer $GITHUB_TOKEN" "$1"
  elif [ -n "${GITHUB_TOKEN:-}" ]; then
    wget -q --header="Authorization: Bearer $GITHUB_TOKEN" -O- "$1"
  elif [ "$DL" = "curl" ]; then
    curl -fsSL "$1"
  else
    wget -qO- "$1"
  fi
}

download() {
  if [ "$DL" = "curl" ]; then
    curl -fsSL -o "$2" "$1"
  else
    wget -qO "$2" "$1"
  fi
}

# The highest llmlint-test-vMAJOR.MINOR.PATCH tag the release list names; a
# prerelease tag (with a `-suffix`) and every llmlint `v*` tag are passed over.
newest_tag() {
  _body="$(api_get "$1")" \
    || err "could not read the release list at $1 (set GITHUB_TOKEN if rate-limited, or pass --version <tag>)"
  _tags="$(
    sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' <<EOF
$_body
EOF
  )" || err "could not read the tags in the release list at $1; pass --version <tag>"
  _newest="$(
    awk -v prefix="$TAG_PREFIX" '
      index($0, prefix) == 1 {
        v = substr($0, length(prefix) + 1)
        if (v !~ /^[0-9]+\.[0-9]+\.[0-9]+$/) next
        split(v, n, ".")
        if (!found || n[1] > a || (n[1] == a && (n[2] > b || (n[2] == b && n[3] > c)))) {
          a = n[1] + 0; b = n[2] + 0; c = n[3] + 0; best = $0; found = 1
        }
      }
      END { if (found) print best }' <<EOF
$_tags
EOF
  )" || err "could not compare the release tags in the list at $1; pass --version <tag>"
  [ -n "$_newest" ] || err "the release list at $1 names no ${TAG_PREFIX}X.Y.Z release; pass --version <tag>"
  printf '%s\n' "$_newest"
}

sha256_of() {
  if have sha256sum; then
    _sum="$(sha256sum "$1")" || err "sha256sum could not read $1; check that TMPDIR is readable"
    printf '%s\n' "${_sum%% *}"
  elif have shasum; then
    _sum="$(shasum -a 256 "$1")" || err "shasum could not read $1; check that TMPDIR is readable"
    printf '%s\n' "${_sum%% *}"
  elif have openssl; then
    _sum="$(openssl dgst -sha256 "$1")" || err "openssl could not read $1; check that TMPDIR is readable"
    printf '%s\n' "${_sum##* }"
  else
    err "no SHA-256 tool (need sha256sum, shasum, or openssl); refusing to install unverified"
  fi
}

# 0 when a Sigstore verifier vouches for the archive; 1 to fall through to the
# checksum root (no verifier, no bundle, or a verifier that could not).
verify_sigstore() {
  _bundle="$1.sigstore.json"
  have cosign || have sigstore || have gh || return 1
  download "$2" "$_bundle" 2>/dev/null || {
    say "no attestation bundle at $2; using the checksum root."
    return 1
  }
  if have cosign && cosign verify-blob-attestation --new-bundle-format --bundle "$_bundle" \
    --type "$PROVENANCE_TYPE" --certificate-oidc-issuer "$OIDC_ISSUER" \
    --certificate-identity-regexp "$PROVENANCE_IDENTITY_RE" "$1" >&2; then
    say "verified: attested by ${REPO}'s release-llmlint-test workflow (cosign)."
    return 0
  fi
  if have sigstore && sigstore verify github --bundle "$_bundle" --offline --repository "$REPO" "$1" >&2; then
    say "verified: attested by ${REPO}'s release workflow (sigstore)."
    return 0
  fi
  if have gh && gh attestation verify "$1" --bundle "$_bundle" --repo "$REPO" >&2; then
    say "verified: attested by ${REPO}'s release workflow (gh)."
    return 0
  fi
  say "no verifier could vouch for the attestation; trying the checksum root."
  return 1
}

verify_archive() {
  verify_sigstore "$1" "$2" && return 0
  [ "$4" = "yes" ] || err "cannot verify $(basename "$1") independently of the mirror:\
 no Sigstore verifier vouched for it, and the only checksum shares the mirror's origin.\
 Install a verifier (cosign, or 'pip install sigstore'), or set\
 LLMLINT_TEST_CHECKSUM_BASE_URL to a root the mirror does not control."
  say "verifying SHA-256 checksum from $3..."
  download "$3" "$1.sha256" || err "checksum download failed from the trust root: $3"
  _expected="$(awk '{print $1}' "$1.sha256")" || err "could not read the checksum file from $3"
  [ -n "$_expected" ] || err "empty checksum file at $3"
  _actual="$(sha256_of "$1")"
  [ "$_expected" = "$_actual" ] \
    || err "checksum mismatch for $(basename "$1") (expected ${_expected}, got ${_actual}); nothing was installed"
  say "checksum OK."
}

main() {
  version="${LLMLINT_TEST_VERSION:-}"
  bindir="${LLMLINT_TEST_INSTALL_DIR:-}"
  release_base="${LLMLINT_TEST_RELEASE_BASE_URL:-}"
  checksum_base="${LLMLINT_TEST_CHECKSUM_BASE_URL:-}"
  releases_url="${LLMLINT_TEST_RELEASES_URL:-$RELEASES_URL_DEFAULT}"
  while [ $# -gt 0 ]; do
    case "$1" in
      --version) version="${2:?--version needs a value}" && shift 2 ;;
      --version=*) version="${1#*=}" && shift ;;
      --to | --bin-dir) bindir="${2:?--to needs a value}" && shift 2 ;;
      --to=* | --bin-dir=*) bindir="${1#*=}" && shift ;;
      --base-url) release_base="${2:?--base-url needs a value}" && shift 2 ;;
      --base-url=*) release_base="${1#*=}" && shift ;;
      -h | --help) usage && exit 0 ;;
      *) err "unknown option: $1 (try --help)" ;;
    esac
  done
  [ -n "$bindir" ] || bindir="${HOME}/.local/bin"
  case "$version" in
    "" | "$TAG_PREFIX"*) ;;
    *) err "--version takes an llmlint-test release tag such as ${TAG_PREFIX}0.1.0, not '$version'" ;;
  esac
  archive_base="${release_base:-$CANONICAL_BASE_URL}"
  archive_base="${archive_base%/}"
  checksum_base="${checksum_base:-$CANONICAL_BASE_URL}"
  checksum_base="${checksum_base%/}"
  if have curl; then
    DL="curl"
  elif have wget; then
    DL="wget"
  else
    err "need curl or wget to download"
  fi
  detect_target
  if [ -z "$version" ]; then
    say "resolving the newest llmlint-test release..."
    version="$(newest_tag "$releases_url")"
  fi

  # release-llmlint-test.yml's names: <tag>-<target>.<ext>, its .sha256 and
  # its .sigstore.json.
  stem="${version}-${TARGET}"
  archive="${stem}.${EXT}"
  if [ -z "$release_base" ] || [ "$checksum_base" != "$archive_base" ]; then
    sum_trusted="yes"
  else
    sum_trusted="no"
  fi
  [ -z "$release_base" ] || say "archive source: ${archive_base} (mirror)"

  tmp="$(mktemp -d 2>/dev/null || mktemp -d -t llmlint-test)" || err "could not create a temporary directory"
  trap 'rm -rf "$tmp"' EXIT INT TERM
  say "downloading ${archive}..."
  download "${archive_base}/${version}/${archive}" "${tmp}/${archive}" \
    || err "download failed: ${archive_base}/${version}/${archive}"
  verify_archive "${tmp}/${archive}" "${archive_base}/${version}/${stem}.sigstore.json" \
    "${checksum_base}/${version}/${stem}.sha256" "$sum_trusted"

  mkdir -p "${tmp}/unpack" || err "could not create ${tmp}/unpack; check that TMPDIR is writable"
  case "$archive" in
    *.tar.gz) tar -xzf "${tmp}/${archive}" -C "${tmp}/unpack" ;;
    *) unzip -q "${tmp}/${archive}" -d "${tmp}/unpack" ;;
  esac || err "could not unpack ${archive}; nothing was installed: re-run, or pick another release with --version <tag>"
  src="${tmp}/unpack/${BIN_FILE}"
  [ -f "$src" ] || err "'$BIN_FILE' is not in ${archive}; pick another release with --version <tag>"
  mkdir -p "$bindir" || err "could not create install directory: $bindir"
  { cp "$src" "${bindir}/${BIN_FILE}" && chmod 0755 "${bindir}/${BIN_FILE}"; } \
    || err "could not install to ${bindir}/${BIN_FILE}; choose a writable directory with --to <dir>"
  say "installed ${BIN} ${version} to ${bindir}/${BIN_FILE}"
  case ":${PATH}:" in
    *":${bindir}:"*) ;;
    *) say "NOTE: ${bindir} is not on your PATH; add it: export PATH=\"${bindir}:\$PATH\"" ;;
  esac
  say "llmlint-test runs llmlint and oneharness: install them with 'pip install llmlint-cli'."
}

main "$@"
