#!/usr/bin/env bash
# Both release workflows' verify-pypi: wait, bounded, until pip itself resolves
# DIST==VERSION, then pip-install it for the job's smoke test.
#
#   bash .github/scripts/pypi-install.sh DIST VERSION
#
# PyPI's JSON API can list a version before the simple index pip reads does
# (v0.4.19: JSON at once, pip "from versions: … 0.4.18" two seconds later), so
# the wait asks pip, with its cache bypassed, rather than the JSON API. Each
# attempt is `pip install --dry-run --no-deps`: it resolves exactly what the
# install will, and installs nothing.
#
# PYPI_WAIT_ATTEMPTS (default 60) and PYPI_WAIT_DELAY (seconds, default 10)
# bound the wait. pip reads its index from its own configuration
# (PIP_INDEX_URL), which the ci-workflows journeys point at a stand-in index.
set -euo pipefail

fail() {
  echo "::error::pypi-install: $*" >&2
  exit 1
}

[ "$#" -eq 2 ] || fail "usage: bash .github/scripts/pypi-install.sh DIST VERSION"
dist="$1" version="$2"
[[ $dist =~ ^[A-Za-z0-9]([A-Za-z0-9._-]*[A-Za-z0-9])?$ ]] \
  || fail "'$dist' is not a distribution name; pass the PyPI project name"
[[ $version =~ ^[0-9]+(\.[0-9]+)*([A-Za-z0-9.+-]*)$ ]] \
  || fail "'$version' is not a release version; pass the version the release tag names"
attempts="${PYPI_WAIT_ATTEMPTS:-60}" delay="${PYPI_WAIT_DELAY:-10}"
[[ $attempts =~ ^[1-9][0-9]{0,3}$ ]] || fail "PYPI_WAIT_ATTEMPTS='$attempts' is not a whole number from 1 to 9999; unset it or give one"
[[ $delay =~ ^[0-9]{1,4}$ ]] || fail "PYPI_WAIT_DELAY='$delay' is not a whole number of seconds up to 9999; unset it or give one"

log="$(mktemp "${TMPDIR:-/tmp}/pypi-install.XXXXXX")" || fail "mktemp failed; check that TMPDIR is writable"
trap 'rm -f "$log" || echo "pypi-install: could not remove $log; delete it by hand" >&2' EXIT
# pip's own account of a failure, or a note that it cannot be read.
show_log() {
  cat "$log" >&2 || echo "pypi-install: pip's output in $log could not be read" >&2
}

spec="$dist==$version"
attempt=1
until pip install --dry-run --no-deps --no-cache-dir --disable-pip-version-check --quiet "$spec" >"$log" 2>&1; do
  if [ "$attempt" -ge "$attempts" ]; then
    show_log
    fail "pip could not resolve $spec after $attempts attempts ${delay}s apart (its last answer above); check that PyPI published $dist $version, then re-run the job"
  fi
  attempt=$((attempt + 1))
  sleep "$delay"
done

pip install --no-cache-dir --disable-pip-version-check "$spec" >"$log" 2>&1 || {
  show_log
  fail "pip resolved $spec but could not install it (above); fix the cause, then re-run the job"
}
echo "installed $spec from PyPI (pip resolved it on attempt $attempt)"
