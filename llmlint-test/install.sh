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
#   2. SHA-256 from canonical GitHub (fallback, when no verifier vouches). A
#      checksum served from the archive mirror's own origin vouches for
#      nothing, so it is refused rather than trusted.
#
# Environment: LLMLINT_TEST_VERSION, LLMLINT_TEST_INSTALL_DIR,
# LLMLINT_TEST_RELEASE_BASE_URL (a mirror for the archive),
# LLMLINT_TEST_CHECKSUM_BASE_URL, LLMLINT_TEST_RELEASES_URL (the release list
# read to find the newest release), GITHUB_TOKEN (lifts the API rate limit).
#
# Covers Linux (x86_64, arm64), Apple Silicon macOS and Windows x86_64 under a
# POSIX shell (Git Bash / MSYS / WSL); elsewhere, `cargo install llmlint-test
# --locked` or `pip install llmlint-test-cli`.
#
# The tag prefix, the signing workflow and the targets below restate
# release-plz's and release-llmlint-test.yml's; tests/release-targets'
# asset_names.rs holds them to those.

# pipefail is POSIX only since 2024 (older dash lacks it), so it is set where
# the shell has it, and the script runs no pipelines: every command's exit
# status is checked on its own.
set -eu
# shellcheck disable=SC3040  # guarded: set only where the shell supports it
if (set -o pipefail) 2>/dev/null; then set -o pipefail; fi

REPO="nickderobertis/llmlint"
BIN="llmlint-test"
TAG_PREFIX="llmlint-test-v"
BIN_FILE="$BIN"
CANONICAL_BASE_URL="https://github.com/$REPO/releases/download"
RELEASES_URL_DEFAULT="https://api.github.com/repos/$REPO/releases?per_page=100"
OIDC_ISSUER="https://token.actions.githubusercontent.com"
PROVENANCE_IDENTITY_RE="^https://github.com/${REPO}/\\.github/workflows/release-llmlint-test\\.yml@"
PROVENANCE_TYPE="https://slsa.dev/provenance/v1"
ELSEWHERE="install with 'pip install llmlint-test-cli' or 'cargo install $BIN --locked' instead"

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
  os="$(uname -s)" || err "uname -s could not name the operating system; $ELSEWHERE"
  arch="$(uname -m)" || err "uname -m could not name the architecture; $ELSEWHERE"
  case "$os" in
    Linux) os_part="unknown-linux-gnu" ext="tar.gz" ;;
    Darwin) os_part="apple-darwin" ext="tar.gz" ;;
    MINGW* | MSYS* | CYGWIN* | Windows_NT)
      os_part="pc-windows-msvc" ext="zip" BIN_FILE="${BIN}.exe"
      ;;
    *) err "unsupported operating system: $os; $ELSEWHERE" ;;
  esac
  case "$arch" in
    x86_64 | amd64) arch_part="x86_64" ;;
    arm64 | aarch64) arch_part="aarch64" ;;
    *) err "unsupported architecture: $arch; $ELSEWHERE" ;;
  esac
  # Under Rosetta an Apple Silicon shell says x86_64; the arm64 build runs there.
  if [ "$os_part" = "apple-darwin" ] && [ "$arch_part" = "x86_64" ] \
    && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = "1" ]; then
    arch_part="aarch64"
  fi
  if [ "$os_part" = "apple-darwin" ] && [ "$arch_part" = "x86_64" ]; then
    err "Intel macOS (x86_64) is not released; $ELSEWHERE"
  fi
  if [ "$ext" = "zip" ] && [ "$arch_part" != "x86_64" ]; then
    err "no prebuilt Windows binary for $arch; $ELSEWHERE"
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
# The list is read as JSON, as GitHub's API answers it: an array of release
# objects, whitespace anywhere, whole (a cut-off answer is refused). Only each
# release's own `tag_name` counts, never one nested in another of its fields.
newest_tag() {
  _body="$(api_get "$1")" \
    || err "could not read the release list at $1 (set GITHUB_TOKEN if rate-limited, or pass --version <tag>)"
  _newest="$(
    LC_ALL=C awk -v prefix="$TAG_PREFIX" '
      function bad(why) { if (!failed) print why; failed = 1; exit 1 }
      # A value may stand here: the list itself at the top, a release in it.
      function want_value(what) {
        if (depth == 0) {
          if (started) bad("there is text after the list")
          if (what != "[") bad("it is not a JSON array")
          started = 1
          return
        }
        if (!(st[depth] == "v" || st[depth] == "first")) bad("a value is out of place")
        if (depth == 1 && what != "{") bad("an entry is not a release object")
      }
      function after_value() { if (depth > 0) st[depth] = "c" }
      function consider(tag, v, n) {
        if (index(tag, prefix) != 1) return
        v = substr(tag, length(prefix) + 1)
        if (v !~ /^[0-9]+\.[0-9]+\.[0-9]+$/) return
        split(v, n, ".")
        n[1] += 0; n[2] += 0; n[3] += 0
        if (!found || n[1] > a || (n[1] == a && (n[2] > b || (n[2] == b && n[3] > c)))) {
          a = n[1]; b = n[2]; c = n[3]; best = tag; found = 1
        }
      }
      {
        line = $0; len = length(line); i = 1
        while (i <= len) {
          ch = substr(line, i, 1)
          if (ch == " " || ch == "\t" || ch == "\r") { i++; continue }
          if (ch == "\"") {
            j = i + 1
            while (j <= len) {
              q = substr(line, j, 1)
              if (q == "\\") { j += 2; continue }
              if (q == "\"") break
              j++
            }
            if (j > len) bad("a string is cut off")
            str = substr(line, i + 1, j - i - 1); i = j + 1
            if (depth > 0 && kind[depth] == "{" && (st[depth] == "k" || st[depth] == "first")) {
              key[depth] = str; st[depth] = ":"
            } else {
              want_value("\"")
              if (depth == 2 && key[2] == "tag_name") consider(str)
              after_value()
            }
            continue
          }
          if (ch == "[" || ch == "{") {
            want_value(ch); depth++; kind[depth] = ch; st[depth] = "first"; i++
            continue
          }
          if (ch == "]" || ch == "}") {
            if (depth == 0 || kind[depth] != (ch == "]" ? "[" : "{")) bad("a bracket does not match")
            if (st[depth] != "c" && st[depth] != "first") bad("a value is missing before " ch)
            depth--; after_value(); i++
            continue
          }
          if (ch == ",") {
            if (depth == 0 || st[depth] != "c") bad("a comma is out of place")
            st[depth] = (kind[depth] == "[") ? "v" : "k"; i++
            continue
          }
          if (ch == ":") {
            if (depth == 0 || st[depth] != ":") bad("a colon is out of place")
            st[depth] = "v"; i++
            continue
          }
          j = i
          while (j <= len && substr(line, j, 1) ~ /[-+.0-9A-Za-z]/) j++
          lit = substr(line, i, j - i)
          if (lit !~ /^(-?[0-9]+(\.[0-9]+)?([eE][-+]?[0-9]+)?|true|false|null)$/) bad("it holds an unexpected \"" ch "\"")
          want_value("literal"); after_value(); i = j
        }
      }
      END {
        if (failed) exit 3
        if (!started) { print "it is empty"; exit 3 }
        if (depth > 0) { print "it is cut off"; exit 3 }
        if (found) print best
      }' <<EOF
$_body
EOF
  )" || err "the release list at $1 is not a JSON array of releases (${_newest}); check LLMLINT_TEST_RELEASES_URL, or pass --version <tag>"
  [ -n "$_newest" ] || err "the release list at $1 names no ${TAG_PREFIX}X.Y.Z release; pass --version <tag>"
  printf '%s\n' "$_newest"
}

# A URL's origin: scheme, host and port, lowercased, without a default port.
# Two bases on one origin are one trust root, whatever paths they name.
origin_of() {
  _authority="${1#*://}"
  _authority="${_authority%%/*}"
  _origin="$(
    tr 'ABCDEFGHIJKLMNOPQRSTUVWXYZ' 'abcdefghijklmnopqrstuvwxyz' <<EOF
${1%%://*}://${_authority}
EOF
  )" || err "could not read the origin of $1; check that tr is installed"
  case "$_origin" in
    https://*:443) _origin="${_origin%:443}" ;;
    http://*:80) _origin="${_origin%:80}" ;;
  esac
  printf '%s\n' "$_origin"
}

# Refuse a URL setting ($1 names it) that is not an http(s) URL naming a host
# and, optionally, a numeric port: no credentials, and, for a base ($3 =
# base) that file names are appended to, no query or fragment.
http_url() {
  case "$2" in
    http://* | https://*) ;;
    *) err "$1 must be an http:// or https:// URL, not '$2'" ;;
  esac
  case "$2" in
    *[[:space:]]* | *\\*) err "$1 must be an http:// or https:// URL without spaces or backslashes, not '$2'" ;;
  esac
  _authority="${2#*://}"
  _authority="${_authority%%/*}"
  _authority="${_authority%%[?#]*}"
  case "$_authority" in
    "" | *[!A-Za-z0-9.:-]* | [.:-]* | *: | *:*:* | *:*[!0-9]*)
      err "$1 must be an http:// or https:// URL naming a host and an optional numeric port, without credentials, not '$2'"
      ;;
  esac
  if [ "$3" = "base" ]; then
    case "$2" in
      *[?#]*) err "$1 is a base URL release file names are appended to, so it takes no query or fragment, not '$2'" ;;
    esac
  fi
}

# Whether the archive's SHA-256 is a digest: 64 lowercase hex digits.
is_sha256() {
  case "$1" in
    "" | *[!0-9a-f]*) return 1 ;;
  esac
  [ "${#1}" -eq 64 ]
}

# The archive's SHA-256 from the first hash tool the host has. What the tool
# prints must be a digest, so one that fails or prints anything else refuses
# the install rather than comparing garbage. That refusal has no journey: the
# host's own tool reading a file this script just wrote cannot be made to fail
# without replacing the tool, which costs a stand-in the e2e suites refuse for
# a branch is_sha256 decides alone; each tool's own path has its journey.
sha256_of() {
  if have sha256sum; then
    _tool="sha256sum"
    _sum="$(sha256sum "$1")" || _sum=""
    _sum="${_sum%% *}"
  elif have shasum; then
    _tool="shasum"
    _sum="$(shasum -a 256 "$1")" || _sum=""
    _sum="${_sum%% *}"
  elif have openssl; then
    _tool="openssl"
    _sum="$(openssl dgst -sha256 "$1")" || _sum=""
    _sum="${_sum##* }"
  else
    err "no SHA-256 tool (need sha256sum, shasum, or openssl); install one (coreutils, perl or openssl) and re-run, or install a Sigstore verifier (cosign, or 'pip install sigstore')"
  fi
  is_sha256 "$_sum" || err "$_tool could not hash $(basename "$1") (it printed '${_sum}'); re-run, and if it repeats install coreutils' sha256sum"
  printf '%s\n' "$_sum"
}

have_verifier() { have cosign || have sigstore || have gh; }

# Refuse an archive no root independent of its mirror vouches for: $1 says
# why no verifier did.
refuse_unverifiable() {
  err "cannot verify the archive independently of the mirror: $1, and the only\
 checksum shares the mirror's origin. Install a verifier (cosign, or 'pip\
 install sigstore'), or set LLMLINT_TEST_CHECKSUM_BASE_URL to a root the mirror\
 does not control."
}

# 0 when a Sigstore verifier vouches for the archive. Otherwise 1, with
# WHY_NOT saying why (empty when no verifier is installed, the usual case) for
# the one line a checksum install ends on, and the verifiers' output kept in
# VERIFY_LOG for a refusal to show.
verify_sigstore() {
  _bundle="$1.sigstore.json"
  VERIFY_LOG="$1.verify.log"
  WHY_NOT=""
  have_verifier || return 1
  download "$2" "$_bundle" 2>/dev/null || {
    WHY_NOT="the release has no attestation bundle at $2"
    return 1
  }
  : >"$VERIFY_LOG"
  if have cosign && cosign verify-blob-attestation --new-bundle-format --bundle "$_bundle" \
    --type "$PROVENANCE_TYPE" --certificate-oidc-issuer "$OIDC_ISSUER" \
    --certificate-identity-regexp "$PROVENANCE_IDENTITY_RE" "$1" >>"$VERIFY_LOG" 2>&1; then
    VERIFIED_BY="its Sigstore provenance (cosign)"
    return 0
  fi
  if have sigstore && sigstore verify github --bundle "$_bundle" --offline --repository "$REPO" "$1" >>"$VERIFY_LOG" 2>&1; then
    VERIFIED_BY="its Sigstore provenance (sigstore)"
    return 0
  fi
  if have gh && gh attestation verify "$1" --bundle "$_bundle" --repo "$REPO" >>"$VERIFY_LOG" 2>&1; then
    VERIFIED_BY="its Sigstore provenance (gh)"
    return 0
  fi
  WHY_NOT="no installed Sigstore verifier vouched for the attestation"
  return 1
}

verify_archive() {
  verify_sigstore "$1" "$2" && return 0
  if [ "$4" != "yes" ]; then
    if [ -s "$VERIFY_LOG" ]; then
      while IFS= read -r _line; do say "  $_line"; done <"$VERIFY_LOG"
    fi
    refuse_unverifiable "${WHY_NOT:-no Sigstore verifier is installed}"
  fi
  download "$3" "$1.sha256" \
    || err "checksum download failed from the trust root: $3; check the network, or set LLMLINT_TEST_CHECKSUM_BASE_URL to a reachable root the mirror does not control"
  _expected=""
  { read -r _expected _ || :; } <"$1.sha256"
  is_sha256 "$_expected" \
    || err "the checksum file at $3 holds no SHA-256 digest; re-run, or pick another release with --version <tag>"
  _actual="$(sha256_of "$1")" || exit 1
  [ "$_expected" = "$_actual" ] \
    || err "checksum mismatch for $(basename "$1") (expected ${_expected}, got ${_actual}); nothing was installed: re-run, and if it repeats the archive is not the released one, so install from GitHub or another mirror"
  VERIFIED_BY="its SHA-256 checksum${WHY_NOT:+, as $WHY_NOT}"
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
  # The tag lands in URLs and file names, so all of it is checked: no slash,
  # `..` or query rides along after the prefix.
  release_re="x${TAG_PREFIX}[0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*"
  if [ -n "$version" ] && ! expr "x$version" : "${release_re}$" >/dev/null \
    && ! expr "x$version" : "${release_re}-[0-9A-Za-z][0-9A-Za-z.]*$" >/dev/null; then
    err "--version takes an llmlint-test release tag such as ${TAG_PREFIX}0.1.0, not '$version'"
  fi
  archive_base="${release_base:-$CANONICAL_BASE_URL}"
  archive_base="${archive_base%/}"
  checksum_base="${checksum_base:-$CANONICAL_BASE_URL}"
  checksum_base="${checksum_base%/}"
  http_url "the archive base URL (--base-url, LLMLINT_TEST_RELEASE_BASE_URL)" "$archive_base" base
  http_url "LLMLINT_TEST_CHECKSUM_BASE_URL" "$checksum_base" base
  http_url "LLMLINT_TEST_RELEASES_URL" "$releases_url" list
  # A mirror whose checksum shares its origin can be trusted only through a
  # verifier, so with none installed nothing is downloaded at all.
  if [ -z "$release_base" ] || [ "$(origin_of "$checksum_base")" != "$(origin_of "$archive_base")" ]; then
    sum_trusted="yes"
  else
    sum_trusted="no"
    have_verifier || refuse_unverifiable "no Sigstore verifier is installed"
  fi
  if have curl; then
    DL="curl"
  elif have wget; then
    DL="wget"
  else
    err "need curl or wget to download; install either and re-run"
  fi
  detect_target
  if [ -z "$version" ]; then
    version="$(newest_tag "$releases_url")"
  fi

  # release-llmlint-test.yml's names: <tag>-<target>.<ext>, its .sha256 and
  # its .sigstore.json.
  stem="${version}-${TARGET}"
  archive="${stem}.${EXT}"

  # `mktemp -d` with no template is GNU and BSD; the `-t` form is older macOS's.
  tmp="$(mktemp -d || mktemp -d -t llmlint-test)" \
    || err "could not create a temporary directory (mktemp's message above); set TMPDIR to a writable directory and re-run"
  trap 'rm -rf "$tmp"' EXIT INT TERM
  download "${archive_base}/${version}/${archive}" "${tmp}/${archive}" \
    || err "download failed: ${archive_base}/${version}/${archive}; check the network and that ${version} is released for ${TARGET}, or pass --version <tag>"
  verify_archive "${tmp}/${archive}" "${archive_base}/${version}/${stem}.sigstore.json" \
    "${checksum_base}/${version}/${stem}.sha256" "$sum_trusted"

  mkdir -p "${tmp}/unpack" || err "could not create ${tmp}/unpack; set TMPDIR to a writable directory and re-run"
  case "$archive" in
    *.tar.gz) tar -xzf "${tmp}/${archive}" -C "${tmp}/unpack" ;;
    *) unzip -q "${tmp}/${archive}" -d "${tmp}/unpack" ;;
  esac || err "could not unpack ${archive}; nothing was installed: re-run, or pick another release with --version <tag>"
  src="${tmp}/unpack/${BIN_FILE}"
  [ -f "$src" ] || err "'$BIN_FILE' is not in ${archive}; pick another release with --version <tag>"
  mkdir -p "$bindir" || err "could not create install directory: $bindir; choose a writable directory with --to <dir>"
  { cp "$src" "${bindir}/${BIN_FILE}" && chmod 0755 "${bindir}/${BIN_FILE}"; } \
    || err "could not install to ${bindir}/${BIN_FILE}; choose a writable directory with --to <dir>"
  case ":${PATH}:" in
    *":${bindir}:"*) on_path="" ;;
    *) on_path="; add ${bindir} to PATH (export PATH=\"${bindir}:\$PATH\")" ;;
  esac
  say "installed ${BIN} ${version} to ${bindir}/${BIN_FILE}, verified by ${VERIFIED_BY}${on_path}; it runs llmlint and oneharness: install them with 'pip install llmlint-cli'"
}

main "$@"
