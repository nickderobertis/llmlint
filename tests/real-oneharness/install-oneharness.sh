#!/usr/bin/env bash
# Install a pinned released oneharness (`oneharness-cli` on PyPI, the prebuilt
# binary wheel) into a private venv under .dev/ and print the binary's path on
# stdout — nothing else. `just test-oneharness` runs its real-oneharness tier
# against it. The argument names the justfile pin: `oneharness-cli-version` (the
# default; `real_oneharness.rs` beside this script holds it to llmlint's
# multi-file floor) or `oneharness-cli-report-version` (the release whose config
# report the mock reproduces) — or `llmlint-test-oneharness-version`, read from
# `llmlint-test/oneharness-version` (the release llmlint-test's judge reader is
# reconciled with; `just bootstrap` installs it, and keeps its wheel in the
# venv's wheelhouse/ for llmlint-test's packaging journey). Idempotent: an existing install at the pin is
# reused. Needs network (PyPI) the first time.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)" \
  || {
    echo "install-oneharness: cannot resolve the repository root; run it by its path from a readable checkout (bash tests/real-oneharness/install-oneharness.sh)" >&2
    exit 1
  }
cd "$ROOT" || {
  echo "install-oneharness: cannot enter $ROOT; make it readable and searchable (chmod u+rx), then re-run" >&2
  exit 1
}
# The pin, read the way scripts/setup-lib.sh's `_justfile_pin` reads every
# `<name>-version := "x.y.z"` pin (inlined so this project needs nothing from
# scripts/). `|| true`: under pipefail a missing pin would otherwise exit here
# silently; grep's own error stays on stderr, so an unreadable justfile names
# its cause above the missing-pin message.
pin="${1:-oneharness-cli-version}"
case "$pin" in
  oneharness-cli-version | oneharness-cli-report-version)
    version="$(grep -E "^$pin :=" justfile | head -n1 | cut -d'"' -f2 || true)"
    if [ -z "$version" ]; then
      echo "install-oneharness: no $pin pin in $ROOT/justfile" >&2
      echo "                    Restore the line: $pin := \"<version>\"" >&2
      exit 1
    fi
    source="$ROOT/justfile"
    example="$pin := \"0.14.0\""
    ;;
  llmlint-test-oneharness-version)
    # The whole file, trailing newlines aside: a second line or a space inside
    # is no version, which the check below refuses, rather than read past.
    # cat's own error stays on stderr, so an unreadable file names its cause.
    if [ ! -e llmlint-test/oneharness-version ]; then
      echo "install-oneharness: no version in $ROOT/llmlint-test/oneharness-version: the file is missing" >&2
      echo "                    Restore the file with one line, a release such as 0.37.0" >&2
      exit 1
    fi
    if ! version="$(cat llmlint-test/oneharness-version)"; then
      echo "install-oneharness: cannot read $ROOT/llmlint-test/oneharness-version (cat's error above)" >&2
      echo "                    Make it readable (chmod u+r), then re-run" >&2
      exit 1
    fi
    if [ -z "$version" ]; then
      echo "install-oneharness: no version in $ROOT/llmlint-test/oneharness-version" >&2
      echo "                    Restore the file with one line, a release such as 0.37.0" >&2
      exit 1
    fi
    source="$ROOT/llmlint-test/oneharness-version"
    example="0.37.0"
    ;;
  *)
    echo "install-oneharness: '$pin' is not a pin this script installs" >&2
    echo "                    Name oneharness-cli-version, oneharness-cli-report-version or llmlint-test-oneharness-version." >&2
    exit 1
    ;;
esac
# The pin names a directory this script deletes and rebuilds, so it must be a
# plain release version: digits and dots, never a path.
if ! [[ "$version" =~ ^[0-9]+(\.[0-9]+){1,3}$ ]]; then
  echo "install-oneharness: $pin in $source is '$version', not a release version" >&2
  echo "                    Set it to one like: $example" >&2
  exit 1
fi

venv="$ROOT/.dev/oneharness-cli-$version"
# A venv lays its executables out in `bin/` on Unix and `Scripts/` on Windows.
find_bin() {
  for b in "$venv/bin/oneharness" "$venv/Scripts/oneharness.exe"; do
    [ -x "$b" ] && {
      printf '%s\n' "$b"
      return 0
    }
  done
  return 1
}

if ! bin="$(find_bin)" || ! "$bin" --version 2>/dev/null | grep -qF "oneharness $version"; then
  py="$(command -v python3 || command -v python || true)"
  if [ -z "$py" ]; then
    echo "install-oneharness: python3 is required to install oneharness-cli==$version" >&2
    echo "                    Install Python 3 (with its venv module), then re-run just test-oneharness." >&2
    exit 1
  fi
  if ! rm -rf "$venv"; then
    echo "install-oneharness: could not remove the stale venv $venv (error above); delete it by hand, then re-run just test-oneharness." >&2
    exit 1
  fi
  if ! "$py" -m venv "$venv" >&2; then
    echo "install-oneharness: $py -m venv could not create $venv" >&2
    echo "                    Install Python's venv module (e.g. python3-venv), then re-run just test-oneharness." >&2
    exit 1
  fi
  pip_py="$venv/bin/python"
  [ -x "$pip_py" ] || pip_py="$venv/Scripts/python.exe"
  if ! "$pip_py" -m pip install --quiet --disable-pip-version-check "oneharness-cli==$version" >&2; then
    echo "install-oneharness: pip could not install oneharness-cli==$version from PyPI" >&2
    echo "                    Check network access to pypi.org, then re-run just test-oneharness." >&2
    exit 1
  fi
  if ! bin="$(find_bin)"; then
    echo "install-oneharness: oneharness-cli==$version installed no oneharness binary in $venv" >&2
    echo "                    Check that PyPI has a wheel for this platform, then delete $venv and re-run just test-oneharness." >&2
    exit 1
  fi
fi
# llmlint-test's packaging journey installs this release's wheel with
# `pip install --no-index`: it runs in the affected tier, where no suite
# reaches PyPI, so this pin keeps the wheel beside its install, fetched once.
if [ "$pin" = llmlint-test-oneharness-version ] \
  && ! compgen -G "$venv/wheelhouse/oneharness_cli-$version-*.whl" >/dev/null; then
  pip_py="$venv/bin/python"
  [ -x "$pip_py" ] || pip_py="$venv/Scripts/python.exe"
  if ! "$pip_py" -m pip download --quiet --disable-pip-version-check --only-binary :all: \
    --dest "$venv/wheelhouse" "oneharness-cli==$version" >&2; then
    echo "install-oneharness: pip could not download the oneharness-cli==$version wheel from PyPI into $venv/wheelhouse" >&2
    echo "                    Check network access to pypi.org, then re-run just bootstrap." >&2
    exit 1
  fi
fi
printf '%s\n' "$bin"
