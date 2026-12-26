#!/usr/bin/env bash
# Install one released tool from PyPI, at the justfile pin the argument names,
# into a private venv under .dev/, and print its binary's path on stdout, nothing
# else: `onevcs-cli-version` (the first onevcs whose `link` llmlint asks) or
# `older-llmlint-cli-version` (an llmlint from before its history moved). `just
# bootstrap` installs both for `llmlint-e2e-released`. Idempotent: an install at
# the pin is reused. Needs network (PyPI) the first time.
set -euo pipefail

fail() {
  echo "install-released: $1" >&2
  exit 1
}

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)" \
  || fail "cannot resolve the repository root; run it by its path from a readable checkout"
pin="${1:-}"
case "$pin" in
  onevcs-cli-version) tool=onevcs ;;
  older-llmlint-cli-version) tool=llmlint ;;
  *) fail "'$pin' is not a pin this script installs; name onevcs-cli-version or older-llmlint-cli-version" ;;
esac
# `|| true`: a missing pin is named below rather than ending the script here.
version="$(grep -E "^$pin :=" "$ROOT/justfile" | head -n1 | cut -d'"' -f2 || true)"
# The pin names a directory this script deletes and rebuilds, so it must be a
# plain release version, never a path.
[[ "$version" =~ ^[0-9]+(\.[0-9]+){1,3}$ ]] \
  || fail "$pin in $ROOT/justfile is '$version', not a release version; set it to one like 0.80.0"

venv="$ROOT/.dev/$tool-cli-$version"
# A venv lays its executables out in `bin/` on Unix and `Scripts/` on Windows.
find_bin() {
  for bin in "$venv/bin/$tool" "$venv/Scripts/$tool.exe"; do
    [ -x "$bin" ] && printf '%s\n' "$bin" && return 0
  done
  return 1
}
if ! bin="$(find_bin)" || ! "$bin" --version 2>/dev/null | grep -qF "$tool $version"; then
  py="$(command -v python3 || command -v python)" \
    || fail "python3 is required to install $tool-cli==$version; install Python 3 with its venv module"
  rm -rf "$venv" || fail "could not remove the stale venv $venv; delete it by hand"
  "$py" -m venv "$venv" >&2 \
    || fail "$py -m venv could not create $venv; install Python's venv module (e.g. python3-venv)"
  pip_py="$venv/bin/python"
  [ -x "$pip_py" ] || pip_py="$venv/Scripts/python.exe"
  "$pip_py" -m pip install --quiet --disable-pip-version-check --no-deps "$tool-cli==$version" >&2 \
    || fail "pip could not install $tool-cli==$version; check network access to pypi.org, then re-run just bootstrap"
  bin="$(find_bin)" || fail "$tool-cli==$version installed no $tool in $venv; check that PyPI has a wheel for this platform"
fi
printf '%s\n' "$bin"
