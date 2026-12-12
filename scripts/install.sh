#!/bin/sh
# llmlint installer, for llmlint and for llmlint-test.
#
# Detect the host platform, download the matching prebuilt binary, verify it
# against a trust root independent of where it was downloaded, and install it
# onto your PATH.
#
# Install the latest release:
#   curl -fsSL https://raw.githubusercontent.com/nickderobertis/llmlint/main/scripts/install.sh | sh
#
# Pin a version or choose where it lands (flags win over the env vars):
#   curl -fsSL .../install.sh | sh -s -- --version v0.1.0 --to ~/.local/bin
#
# Install llmlint-test, the rule-testing tool released from this repository
# under its own `llmlint-test-v*` tags, instead:
#   curl -fsSL .../install.sh | sh -s -- --package llmlint-test
# Its releases are never the repository's latest, so the newest one is the
# highest `llmlint-test-vX.Y.Z` tag `git ls-remote` lists; without git, pass
# the release with --version llmlint-test-vX.Y.Z.
#
# Behind a release-proxy mirror (a network that can reach a mirror but not
# github.com), point the archive download at it:
#   LLMLINT_RELEASE_BASE_URL=https://mirror.example/llmlint sh install.sh
# The archive comes from the mirror, but its integrity is still checked against
# a trust root that the mirror does not control (see "Verification" below).
#
# Equivalent environment variables: LLMLINT_PACKAGE, LLMLINT_VERSION,
# LLMLINT_INSTALL_DIR, LLMLINT_RELEASE_BASE_URL, LLMLINT_CHECKSUM_BASE_URL;
# LLMLINT_API_URL replaces the GitHub API's repository URL llmlint's latest
# release is resolved from, and LLMLINT_GIT_URL the repository whose tags
# llmlint-test's newest release is found among.
# Set GITHUB_TOKEN to lift the GitHub API rate limit when resolving "latest".
#
# Covers Linux (x86_64, arm64), Apple Silicon macOS (arm64) and Windows x86_64
# under a POSIX shell (Git Bash / MSYS / WSL). Intel macOS is refused: it is no
# longer released. For native Windows PowerShell or unpublished targets, use
# `cargo install llmlint --locked`.
#
# Verification. Like the tool it installs, this script never weakens silently: it
# aborts rather than install a binary it cannot vouch for, and — crucially — it
# never trusts a mirror to attest its own download. Two independent roots, tried
# in order:
#   1. Sigstore build-provenance attestation (preferred). Each release ships a
#      `.sigstore.json` bundle beside the archive; when a verifier is present —
#      `cosign`, the official `sigstore` Python client (`pip install sigstore`),
#      or `gh` — the bundle is verified OFFLINE against the keyless signature
#      bound to this repo's release workflow. The trusted digest comes from the
#      SIGNED attestation itself — no checksum file is consulted — so a mirror
#      cannot forge it. Served alongside the archive (from the mirror), it needs
#      no GitHub API and works behind a mirror that can't reach github.com. No
#      key or secret required. Where GitHub itself is unreachable, a verifier is
#      still one package-registry install away: `pip install sigstore`,
#      `npm i -g @sigstore/cli`, or `go install .../cosign@latest` (the Go module
#      proxy, not github.com).
#   2. SHA-256 checksum from canonical GitHub (fallback, only when no verifier is
#      installed). The `.sha256` is fetched from the release on github.com, NOT
#      from the mirror. A checksum that shares the mirror's origin is no trust
#      root at all — the mirror would serve a matching tampered checksum — so the
#      installer REFUSES it (install a verifier instead) rather than trust the
#      mirror to vouch for its own download.
# If nothing independent of the mirror can vouch for the archive, the install
# aborts.

# POSIX sh has no portable pipefail (dash lacks it), so this script runs no
# pipelines: every command's exit status is checked on its own.
set -eu

REPO="nickderobertis/llmlint"

# Canonical release host. The archive may be fetched from a mirror (see
# LLMLINT_RELEASE_BASE_URL), but checksums default to this host so the integrity
# root stays independent of the (possibly untrusted) mirror.
CANONICAL_BASE_URL="https://github.com/$REPO/releases/download"

# Expected keyless identity of the release workflow that signs the archives.
# A valid Sigstore bundle must carry this OIDC issuer and a signing-certificate
# identity for the package's release workflow (see select_package), so a
# mirror cannot substitute its own signed artifact.
OIDC_ISSUER="https://token.actions.githubusercontent.com"
# actions/attest-build-provenance emits SLSA provenance v1; constrain cosign to
# that predicate so it can't match some other attestation over the same digest.
PROVENANCE_TYPE="https://slsa.dev/provenance/v1"

say() { printf '%s\n' "$*" >&2; }
err() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}
have() { command -v "$1" >/dev/null 2>&1; }

usage() {
  cat >&2 <<EOF
Install the prebuilt llmlint (or llmlint-test) binary.

Usage: install.sh [--package <name>] [--version <tag>] [--to <dir>] [--base-url <url>]

  --package <name>  llmlint (default) or llmlint-test.
  --version <tag>   Release tag to install, e.g. v0.1.0 or llmlint-test-v0.1.0
                    (default: the package's newest release).
  --to <dir>        Install directory (default: ~/.local/bin).
  --base-url <url>  Download the archive from this mirror instead of GitHub.
                    Integrity is still checked against a root the mirror does
                    not control (Sigstore attestation, or canonical checksum).
  -h, --help        Show this help.

Environment: LLMLINT_PACKAGE, LLMLINT_VERSION, LLMLINT_INSTALL_DIR,
LLMLINT_RELEASE_BASE_URL, LLMLINT_CHECKSUM_BASE_URL, LLMLINT_API_URL,
LLMLINT_GIT_URL, GITHUB_TOKEN.
EOF
}

# The binary, tag prefix, asset-name prefix and signing workflow of the
# package to install. The tag prefixes are release-plz's git_tag_name for each
# package, and the workflows the ones that attest its archives;
# tests/release-targets' asset_names.rs holds them to those.
select_package() {
  case "$1" in
    llmlint)
      BIN="llmlint"
      TAG_PREFIX="v"
      ASSET_PREFIX="llmlint-"
      PROVENANCE_IDENTITY_RE="^https://github.com/${REPO}/\\.github/workflows/release\\.yml@"
      NEXT_STEP="run 'llmlint doctor' to confirm oneharness is reachable."
      ;;
    llmlint-test)
      BIN="llmlint-test"
      TAG_PREFIX="llmlint-test-v"
      # Its tag already names it: llmlint-test-v0.1.0-<target>.tar.gz.
      ASSET_PREFIX=""
      PROVENANCE_IDENTITY_RE="^https://github.com/${REPO}/\\.github/workflows/release-llmlint-test\\.yml@"
      NEXT_STEP="llmlint-test runs llmlint and oneharness: install them with 'pip install llmlint-cli'."
      ;;
    *) err "unknown package: $1 (llmlint or llmlint-test)" ;;
  esac
  # Overridden to `<bin>.exe` on Windows targets by detect_target.
  BIN_FILE="$BIN"
}

# Refuse a tag that is not the package's own ${TAG_PREFIX}X.Y.Z[-pre][+build],
# each number at most 9 digits, wherever it came from (--version,
# LLMLINT_VERSION, the API's answer): the tag is a directory of every download
# URL and part of each temporary file name, so nothing else — no `/`, no `..`
# — may reach them. Plain shell, so it needs no tool beyond the shell.
check_tag() {
  _v="${1#"$TAG_PREFIX"}"
  _core="${_v%%[-+]*}"
  _ok="yes"
  case "$1" in "$TAG_PREFIX"?*) ;; *) _ok="" ;; esac
  case "$_v" in *[!0-9A-Za-z.+-]*) _ok="" ;; esac
  case "$_core" in *.*.*.*) _ok="" ;; *.*.*) ;; *) _ok="" ;; esac
  _x="${_core%%.*}" _z="${_core##*.}"
  _y="${_core#*.}" && _y="${_y%.*}"
  for _num in "$_x" "$_y" "$_z"; do
    case "$_num" in "" | *[!0-9]* | 0?* | ??????????*) _ok="" ;; esac
  done
  # Then an optional -<prerelease>, then an optional +<build>: each one or
  # more dot-separated identifiers of [0-9A-Za-z-], none empty.
  _rest="${_v#"$_core"}"
  _pre="${_rest%%+*}"
  _build="${_rest#"$_pre"}"
  for _ids in "$_pre" "$_build"; do
    [ -n "$_ids" ] || continue
    case "${_ids#?}" in "" | .* | *. | *..* | *[!0-9A-Za-z.-]*) _ok="" ;; esac
  done
  [ -n "$_ok" ] || err "'$1' is not a $BIN release tag; pass the release with --version ${TAG_PREFIX}X.Y.Z (each number at most 9 digits)"
}

# Map `uname` output to a published Rust target triple, archive extension, and
# (on Windows) the `.exe` binary name. The triples must match the targets the
# release workflow builds (.github/workflows/release.yml). Unsupported pairs
# abort with guidance.
detect_target() {
  os="$(uname -s)"
  arch="$(uname -m)"

  case "$os" in
    Linux)
      os_part="unknown-linux-gnu"
      ext="tar.gz"
      ;;
    Darwin)
      os_part="apple-darwin"
      ext="tar.gz"
      ;;
    MINGW* | MSYS* | CYGWIN* | Windows_NT)
      os_part="pc-windows-msvc"
      ext="zip"
      BIN_FILE="${BIN}.exe"
      ;;
    *) err "unsupported operating system: $os" ;;
  esac

  case "$arch" in
    x86_64 | amd64) arch_part="x86_64" ;;
    arm64 | aarch64) arch_part="aarch64" ;;
    *) err "unsupported architecture: $arch" ;;
  esac

  # The release workflow builds macOS for Apple Silicon only; Intel macOS is no
  # longer released, so refuse before fetching an archive that does not exist.
  # A shell running under Rosetta on Apple Silicon reports x86_64 too, but the
  # kernel says it is translated, and the arm64 build runs natively there.
  if [ "$os_part" = "apple-darwin" ] && [ "$arch_part" = "x86_64" ] \
    && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = "1" ]; then
    arch_part="aarch64"
  fi
  if [ "$os_part" = "apple-darwin" ] && [ "$arch_part" = "x86_64" ]; then
    err "Intel macOS (x86_64) is no longer supported: releases ship Apple Silicon (arm64) macOS only; install from source with 'cargo install $BIN --locked'"
  fi

  # The release matrix publishes Windows for x86_64 only.
  if [ "$ext" = "zip" ] && [ "$arch_part" != "x86_64" ]; then
    err "no prebuilt Windows binary for $arch; install with 'cargo install $BIN --locked'"
  fi

  TARGET="${arch_part}-${os_part}"
  EXT="$ext"
}

# Fetch a URL to stdout. Used only for the GitHub API call, so it carries the
# optional token; release-asset downloads stay tokenless to avoid sending an
# Authorization header to the redirected (signed) asset URL.
api_get() {
  _url="$1"
  if [ "$DL" = "curl" ]; then
    if [ -n "${GITHUB_TOKEN:-}" ]; then
      curl -fsSL -H "Authorization: Bearer $GITHUB_TOKEN" "$_url"
    else
      curl -fsSL "$_url"
    fi
  else
    if [ -n "${GITHUB_TOKEN:-}" ]; then
      wget --header="Authorization: Bearer $GITHUB_TOKEN" -qO- "$_url"
    else
      wget -qO- "$_url"
    fi
  fi
}

# Download a release asset (follows redirects) to a file.
download() {
  _url="$1"
  _out="$2"
  if [ "$DL" = "curl" ]; then
    curl -fsSL -o "$_out" "$_url"
  else
    wget -qO "$_out" "$_url"
  fi
}

# Resolve the latest release tag by reading "tag_name" from the GitHub API.
latest_tag() {
  _body="$(api_get "$API_URL/releases/latest")" \
    || err "could not query the latest release (set GITHUB_TOKEN if rate-limited)"
  _tag="$(
    sed -n -E '/"tag_name"/{s/.*"tag_name":[[:space:]]*"([^"]+)".*/\1/p;q;}' <<EOF
$_body
EOF
  )" || err "could not read the latest release tag from the GitHub API's answer; pass the release with --version <tag>"
  [ -n "$_tag" ] || err "could not parse the latest release tag from the GitHub API; pass the release with --version <tag>"
  printf '%s\n' "$_tag"
}

# The newest release of a package whose releases are not the repository's
# latest: the highest ${TAG_PREFIX}X.Y.Z tag in the repository, as
# `git ls-remote` lists them (one answer, no pages, no JSON). Every line must
# be `<sha>TAB refs/tags/${TAG_PREFIX}<semver>`, or the whole listing is
# refused rather than read in part; prereleases are valid and passed over.
# Each version component is at most 9 digits, so the integer comparisons
# below always stay in range: a longer one refuses the listing too.
newest_tag() {
  have git || err "need git to find the newest $BIN release: install git (https://git-scm.com/downloads, or your package manager), or pass the release with --version ${TAG_PREFIX}X.Y.Z"
  _refs="$(GIT_TERMINAL_PROMPT=0 git ls-remote --tags --refs "$GIT_URL" "refs/tags/${TAG_PREFIX}*")" \
    || err "could not list the tags of $GIT_URL (above); pass the release with --version ${TAG_PREFIX}X.Y.Z"
  _none="$GIT_URL has no ${TAG_PREFIX}X.Y.Z release tag; pass the release with --version ${TAG_PREFIX}X.Y.Z"
  [ -n "$_refs" ] || err "$_none"
  # TAG_PREFIX holds no ERE metacharacter, so it matches itself.
  _n='(0|[1-9][0-9]{0,8})'
  _id='[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*'
  _line="^[0-9a-f]{40}$(printf '\t')refs/tags/${TAG_PREFIX}${_n}\.${_n}\.${_n}(-${_id})?(\+${_id})?\$"
  _bad="" _st=0
  _bad="$(
    grep -Ev "$_line" <<EOF
$_refs
EOF
  )" || _st=$?
  case "$_st" in
    0) err "git ls-remote listed a line that is not '<sha>TAB refs/tags/${TAG_PREFIX}<semver>' (each number at most 9 digits): ${_bad%%
*}; pass the release with --version ${TAG_PREFIX}X.Y.Z" ;;
    1) ;;
    *) err "grep could not check the tags git ls-remote listed (above); pass the release with --version ${TAG_PREFIX}X.Y.Z" ;;
  esac
  _best=""
  while IFS= read -r _ref; do
    [ -n "$_ref" ] || continue
    _tag="${_ref#*refs/tags/}"
    _v="${_tag#"$TAG_PREFIX"}"
    case "$_v" in *[-+]*) continue ;; esac
    _x="${_v%%.*}" _z="${_v##*.}"
    _y="${_v#*.}" && _y="${_y%.*}"
    if [ -z "$_best" ] || [ "$_x" -gt "$_bx" ] \
      || { [ "$_x" -eq "$_bx" ] && { [ "$_y" -gt "$_by" ] \
        || { [ "$_y" -eq "$_by" ] && [ "$_z" -gt "$_bz" ]; }; }; }; then
      _best="$_tag" _bx="$_x" _by="$_y" _bz="$_z"
    fi
  done <<EOF
$_refs
EOF
  [ -n "$_best" ] || err "$_none"
  printf '%s\n' "$_best"
}

# Print the SHA-256 of a file using whichever tool is available. Aborts when
# none is found rather than skip verification.
sha256_of() {
  _f="$1"
  if have sha256sum; then
    _sum="$(sha256sum "$_f")" || err "sha256sum could not read $_f (above); check that TMPDIR is readable, then re-run"
    printf '%s\n' "${_sum%% *}"
  elif have shasum; then
    _sum="$(shasum -a 256 "$_f")" || err "shasum could not read $_f (above); check that TMPDIR is readable, then re-run"
    printf '%s\n' "${_sum%% *}"
  elif have openssl; then
    _sum="$(openssl dgst -sha256 "$_f")" || err "openssl could not read $_f (above); check that TMPDIR is readable, then re-run"
    printf '%s\n' "${_sum##* }"
  else
    err "no SHA-256 tool (need sha256sum, shasum, or openssl); refusing to install unverified"
  fi
}

# Try to verify the archive from its Sigstore build-provenance bundle, using
# whichever standalone verifier is installed — `cosign` (vendor-neutral, pins the
# exact signing workflow + predicate type), then `sigstore` (the official Python
# client, `pip install sigstore` — the easiest bootstrap where only package
# registries are reachable; pins the repository identity), then `gh` with
# `--bundle`. All three verify OFFLINE: the bundle is served alongside the
# archive, so this works behind a mirror that can't reach github.com, and the
# signature is bound to this repo's release workflow, so the mirror can't forge
# it. Returns 0 on a good verification; 1 to fall through to the checksum root
# (no verifier installed, no bundle published, or a tooling/soft failure). A
# real tamper still fails closed — the checksum root then rejects the archive.
verify_sigstore() {
  _archive="$1"    # local path to the downloaded archive
  _bundle_url="$2" # bundle URL (served with the archive)
  _bundle="${_archive}.sigstore.json"

  have cosign || have sigstore || have gh || return 1

  download "$_bundle_url" "$_bundle" 2>/dev/null || {
    say "no attestation bundle at ${_bundle_url}; using the checksum root."
    return 1
  }

  if have cosign; then
    say "verifying build provenance with cosign (Sigstore, offline)..."
    if _said="$(cosign verify-blob-attestation \
      --new-bundle-format \
      --bundle "$_bundle" \
      --type "$PROVENANCE_TYPE" \
      --certificate-oidc-issuer "$OIDC_ISSUER" \
      --certificate-identity-regexp "$PROVENANCE_IDENTITY_RE" \
      "$_archive" 2>&1)"; then
      say "verified: attested by ${REPO}'s release workflow (cosign)."
      return 0
    fi
    say "cosign could not verify the attestation; trying the next root. cosign said:"
    printf '%s\n' "$_said" >&2
  fi

  # sigstore-python pins the repository (any workflow in $REPO may sign) —
  # slightly looser than cosign's workflow-pinned regexp, but still nothing a
  # mirror or third party can forge.
  if have sigstore; then
    say "verifying build provenance with sigstore-python (offline)..."
    if _said="$(sigstore verify github \
      --bundle "$_bundle" \
      --offline \
      --repository "$REPO" \
      "$_archive" 2>&1)"; then
      say "verified: attested by ${REPO}'s release workflow (sigstore)."
      return 0
    fi
    say "sigstore could not verify the attestation; trying the next root. sigstore said:"
    printf '%s\n' "$_said" >&2
  fi

  if have gh; then
    say "verifying build provenance with gh (Sigstore, offline)..."
    if _said="$(gh attestation verify "$_archive" --bundle "$_bundle" --repo "$REPO" 2>&1)"; then
      say "verified: attested by ${REPO}'s release workflow (gh)."
      return 0
    fi
    say "gh could not verify the attestation; trying the next root. gh said:"
    printf '%s\n' "$_said" >&2
  fi

  return 1
}

# Verify the downloaded archive against a trust root that is INDEPENDENT of the
# (possibly mirrored) source it was downloaded from. Preferred: the Sigstore
# build-provenance bundle (see verify_sigstore) — there the trusted digest comes
# from the signed attestation itself, so no checksum file is trusted at all.
# Fallback (only when no verifier is installed): a SHA-256 checksum from a root
# that is NOT the mirror. A checksum that shares the mirror's origin is no trust
# root at all — a tampered mirror would serve a matching tampered checksum — so
# we refuse it rather than fetch it. Aborts if nothing independent vouches for
# the archive, so a tampered mirror can never yield an installed binary.
verify_archive() {
  _archive="$1"     # local path to the downloaded archive
  _bundle_url="$2"  # Sigstore bundle URL (served with the archive)
  _sum_url="$3"     # checksum URL on the independent trust root
  _sum_trusted="$4" # "yes" iff _sum_url is independent of the mirror

  if verify_sigstore "$_archive" "$_bundle_url"; then
    return 0
  fi

  if [ "$_sum_trusted" != "yes" ]; then
    err "cannot verify $(basename "$_archive") independently of the mirror:\
 no Sigstore verifier vouched for it, and the only checksum shares the mirror's\
 origin so it is not an independent trust root. Install a verifier (cosign, or\
 'pip install sigstore'), or set LLMLINT_CHECKSUM_BASE_URL to a root the mirror\
 does not control."
  fi

  say "verifying SHA-256 checksum from ${_sum_url}..."
  download "$_sum_url" "${_archive}.sha256" \
    || err "checksum download failed from the trust root: ${_sum_url}"
  _expected="$(awk '{print $1}' "${_archive}.sha256")"
  [ -n "$_expected" ] || err "empty checksum file at ${_sum_url}"
  _actual="$(sha256_of "$_archive")"
  [ "$_expected" = "$_actual" ] || err \
    "checksum mismatch for $(basename "$_archive") (expected ${_expected}, got ${_actual})"
  say "checksum OK."
}

extract() {
  _archive="$1"
  _dest="$2"
  case "$_archive" in
    *.tar.gz) tar -xzf "$_archive" -C "$_dest" ;;
    *.zip)
      have unzip || err "need 'unzip' to extract $_archive"
      unzip -q "$_archive" -d "$_dest"
      ;;
    *) err "unknown archive type: $_archive" ;;
  esac
}

main() {
  package="${LLMLINT_PACKAGE:-llmlint}"
  version="${LLMLINT_VERSION:-}"
  bindir="${LLMLINT_INSTALL_DIR:-}"
  release_base="${LLMLINT_RELEASE_BASE_URL:-}"
  checksum_base="${LLMLINT_CHECKSUM_BASE_URL:-}"

  while [ $# -gt 0 ]; do
    case "$1" in
      --package)
        package="${2:?--package needs a value}"
        shift 2
        ;;
      --package=*)
        package="${1#*=}"
        shift
        ;;
      --version)
        version="${2:?--version needs a value}"
        shift 2
        ;;
      --version=*)
        version="${1#*=}"
        shift
        ;;
      --to | --bin-dir)
        bindir="${2:?--to needs a value}"
        shift 2
        ;;
      --to=* | --bin-dir=*)
        bindir="${1#*=}"
        shift
        ;;
      --base-url)
        release_base="${2:?--base-url needs a value}"
        shift 2
        ;;
      --base-url=*)
        release_base="${1#*=}"
        shift
        ;;
      -h | --help)
        usage
        exit 0
        ;;
      *) err "unknown option: $1 (try --help)" ;;
    esac
  done

  [ -n "$bindir" ] || bindir="${HOME}/.local/bin"
  select_package "$package"
  API_URL="${LLMLINT_API_URL:-https://api.github.com/repos/$REPO}"
  API_URL="${API_URL%/}"
  GIT_URL="${LLMLINT_GIT_URL:-https://github.com/$REPO.git}"

  # Archive comes from the mirror when set, else canonical GitHub. Checksums
  # default to canonical GitHub so the integrity root is independent of the
  # mirror; strip any trailing slash so URL joins stay clean.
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

  # llmlint: ignore-block[tool_output_is_signal] llmlint's established installer output, on main before this change and asserted by scripts/tests/tooling.rs: its resolve, download, checksum and PATH lines are what copies already in use print; this change adds no progress line (the llmlint-test next step shares the one result line), and quieting success for both packages is a tracked follow-up
  if [ -z "$version" ]; then
    say "resolving latest release..."
    if [ "$BIN" = "llmlint" ]; then version="$(latest_tag)"; else version="$(newest_tag)"; fi
  fi
  check_tag "$version"

  # These names are release.yml's (and release-llmlint-test.yml's);
  # tests/release-targets/asset_names.rs holds them equal for every released
  # target.
  archive="${ASSET_PREFIX}${version}-${TARGET}.${EXT}"
  # The release action names the checksum asset by replacing the archive
  # extension with `.sha256` (not appending), e.g. llmlint-v0.1.0-<t>.sha256.
  sumfile="${ASSET_PREFIX}${version}-${TARGET}.sha256"
  # The release workflow publishes the Sigstore bundle beside the archive.
  bundlefile="${ASSET_PREFIX}${version}-${TARGET}.sigstore.json"
  archive_url="${archive_base}/${version}/${archive}"
  bundle_url="${archive_base}/${version}/${bundlefile}"
  sum_url="${checksum_base}/${version}/${sumfile}"

  # The checksum root is an independent trust root only when the archive did
  # not come from a mirror, or the checksum lives somewhere other than that
  # mirror. When it isn't, the Sigstore bundle (whose signed digest a mirror
  # can't forge) is the only trustworthy root; verify_archive refuses a
  # mirror-origin checksum rather than trust the mirror to vouch for itself.
  if [ -z "$release_base" ] || [ "$checksum_base" != "$archive_base" ]; then
    sum_trusted="yes"
  else
    sum_trusted="no"
  fi
  [ -z "$release_base" ] || say "archive source: ${archive_base} (mirror)"

  tmp="$(mktemp -d 2>/dev/null || mktemp -d -t llmlint)" \
    || err "could not create a temporary directory"
  trap 'rm -rf "$tmp"' EXIT INT TERM

  say "downloading ${archive} (${version})..."
  download "${archive_url}" "${tmp}/${archive}" \
    || err "download failed: ${archive_url}"

  verify_archive "${tmp}/${archive}" "${bundle_url}" "${sum_url}" "${sum_trusted}"

  mkdir -p "${tmp}/unpack" || err "could not create ${tmp}/unpack to unpack the archive into; check that TMPDIR is writable"
  extract "${tmp}/${archive}" "${tmp}/unpack" \
    || err "could not unpack ${archive} (above); the archive is damaged, so nothing was installed: re-run, or pick another release with --version <tag>"

  src="${tmp}/unpack/${BIN_FILE}"
  if [ ! -f "$src" ]; then
    # taiki-e/upload-rust-binary-action keeps the binary at the archive
    # root, but fall back to a search so a leading-dir layout still works.
    src="$(find "${tmp}/unpack" -type f -name "$BIN_FILE" -print)" \
      || err "could not search ${tmp}/unpack for '$BIN_FILE' (above); check that TMPDIR is readable, then re-run"
    src="${src%%
*}"
    { [ -n "$src" ] && [ -f "$src" ]; } || err "binary '$BIN_FILE' not found in ${archive}; pick another release with --version <tag>"
  fi

  mkdir -p "$bindir" || err "could not create install directory: $bindir"
  dest="${bindir}/${BIN_FILE}"
  if have install; then
    install -m 0755 "$src" "$dest" || err "could not install to $dest"
  else
    { cp "$src" "$dest" && chmod 0755 "$dest"; } || err "could not install to $dest; choose a writable directory with --to <dir>"
  fi

  say "installed ${BIN} ${version} to ${dest}; ${NEXT_STEP}"

  case ":${PATH}:" in
    *":${bindir}:"*) ;;
    *)
      say ""
      say "NOTE: ${bindir} is not on your PATH. Add it to your shell profile:"
      say "  export PATH=\"${bindir}:\$PATH\""
      ;;
  esac
  # llmlint: ignore-end[tool_output_is_signal]
}

main "$@"
