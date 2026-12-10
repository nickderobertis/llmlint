# shellcheck shell=bash
# THROWAWAY visual-spike scenes (never landed), sourced by screenshots.sh when
# SCREENSHOTS_SPIKE_VISUAL=1. Renders each view through the same pinned freeze and
# freeze_flags as every other scene, as PNG (the plan store takes raster assets), into
# shots/current/spike-visual/ (gitignored). Uses screenshots.sh's llmlint_bin, mock_bin,
# fixture and freeze_flags.
spike_dir="$repo_root/screenshots/spike-visual"
spike_out="$repo_root/shots/current/spike-visual"
spike_tmp="$(mktemp -d)"
rm -rf "$spike_out"
mkdir -p "$spike_out"

prompt() { printf '\033[2m$\033[0m \033[1m%s\033[0m\n' "$*"; }

spike_render() {
  freeze "$1" "${freeze_flags[@]}" -o "$spike_out/$2" </dev/null >&2
  echo "screenshots: spike-visual wrote $spike_out/$2" >&2
}

# 1-3: the stub llmlint-test.
{
  prompt llmlint-test run
  bash "$spike_dir/llmlint-test" run || true
} >"$spike_tmp/1.ansi" 2>&1
spike_render "$spike_tmp/1.ansi" 1-llmlint-test-run.png

{
  prompt llmlint-test check
  bash "$spike_dir/llmlint-test" check || true
} >"$spike_tmp/2.ansi" 2>&1
spike_render "$spike_tmp/2.ansi" 2-llmlint-test-check.png

{
  prompt llmlint-test register 5be20d1
  bash "$spike_dir/llmlint-test" register 5be20d1 || true
  echo
  prompt llmlint-test register 8c2e6aa
  bash "$spike_dir/llmlint-test" register 8c2e6aa || true
} >"$spike_tmp/3.ansi" 2>&1
spike_render "$spike_tmp/3.ansi" 3-llmlint-test-register.png

# 4: `llmlint lint --diff` in a scratch git repo built from the lint fixture: the
# committed fixture, then a working-tree change adding one function. Before = the real,
# unchanged llmlint over that change; after = the same change plus an ignore directive
# naming a rule no config declares, under the mocked --unknown-rule-ignores warn.
spike_repo="$spike_tmp/repo"
mkdir -p "$spike_repo"
cp -R "$fixture/llmlint.yml" "$fixture/src" "$spike_repo/"
git -C "$spike_repo" init -q
git -C "$spike_repo" add -A
git -C "$spike_repo" -c user.name=spike -c user.email=spike@example.invalid commit -qm fixture
lint_run=(lint --diff -c llmlint.yml --oneharness-bin "$mock_bin" --color always --max-parallel 1)

printf '\npub fn delete_user() {}\n' >>"$spike_repo/src/users.rs"
{
  prompt llmlint lint --diff
  (cd "$spike_repo" && LLMLINT_MOCK_VERDICTS="$fixture/verdicts.json" \
    LLMLINT_MOCK_STATE="$spike_tmp/state-before" "$llmlint_bin" "${lint_run[@]}" 2>/dev/null) || true
} >"$spike_tmp/4-before.ansi"
spike_render "$spike_tmp/4-before.ansi" 4-lint-unknown-rule-ignore-before.png

git -C "$spike_repo" checkout -q src/users.rs
printf '\n// llmlint: ignore[handlers_return_json] legacy endpoint, kept for old clients\npub fn delete_user() {}\n' \
  >>"$spike_repo/src/users.rs"
{
  prompt llmlint lint --diff --unknown-rule-ignores warn
  (cd "$spike_repo" && LLMLINT_MOCK_VERDICTS="$fixture/verdicts.json" \
    LLMLINT_MOCK_STATE="$spike_tmp/state-after" bash "$spike_dir/llmlint-warn" "$llmlint_bin" \
    "${lint_run[@]}" --unknown-rule-ignores warn 2>/dev/null) || true
} >"$spike_tmp/4-after.ansi"
spike_render "$spike_tmp/4-after.ansi" 4-lint-unknown-rule-ignore-after.png

rm -rf "$spike_tmp"
