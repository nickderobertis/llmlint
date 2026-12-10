# Terminal screenshots

Deterministic SVG screenshots of llmlint's **real** colorized output, gated by
[screencomp](https://github.com/nickderobertis/screencomp). Informational, like
the benches — **never part of `just check` or the CI gate**; the `Visual docs`
workflow (`.github/workflows/visual-docs.yml`) owns the comparison on PRs.

## What it is

`screenshots/screenshots.sh` drives the **real release `llmlint` binary** against the
mock-oneharness fixture in `fixture/` — exactly as the e2e suite does — so the
captured text is genuine CLI output; only the judge verdicts are scripted
(`fixture/verdicts.json`), so there is no model, network, or cost. Each scene is
rendered to an SVG by [`freeze`](https://github.com/charmbracelet/freeze).

One shot per command (the scene list is `screenshots.sh`'s), so the gallery
documents the whole CLI surface. `lint` has three views: the default report,
`-v` (every rule itemized), and the stderr debug view — its own scene because it
is the only thing `-v` adds beyond the itemized report. `multi-judge` keeps the
per-judge breakdown out of the headline scene, with its own fixture pinned by
`-c` so discovery never merges the two.

**Consistent text size.** Every scene is rendered at a fixed window width
(`freeze --width 835`, with `--wrap 92` folding the few over-wide lines), so the
gallery/README — which display each SVG at one fixed width — render the text at
the same size on every card. Without this, auto-width made a narrow `init` scale
up huge and a wide `config` shrink.

**Path normalization** (so the bytes/hashes are identical on every machine):
- `config`'s lone source is captured with its fixture-dir prefix stripped
  (leaving the natural `llmlint.yml`).
- `doctor` resolves the mock via `PATH` as a bare `oneharness` (no absolute
  override path). The mock reports `oneharness 0.2.529 (mock)`, so the shot shows
  that `(mock)` marker — honest about where the number comes from.
- `debug` carries three per-run paths (the mock binary, the generated `--schema`
  tempfile, and `--cwd`); the script rewrites each to a fixed placeholder
  (`oneharness`, `/tmp/llmlint-schema.json`, `.`).

## Why it is byte-reproducible (and needs no container)

screencomp gates on the **hash** of each image, so capture must be deterministic.
Unlike a rasterized PNG (whose anti-aliasing drifts across CPUs — why the web
app in `allowlister-remote` captures inside a pinned Playwright container), an
SVG is pure layout math. We pin both inputs:

- **`freeze` is version-pinned** (`just`'s `freeze-version`, which
  `screenshots-tools` installs, and `freeze_version` in
  `screenshots/ci-install-freeze.sh`, which CI's `capture-command` runs; an e2e
  journey holds the two equal).
- **The font is vendored** (`fonts/JetBrainsMono-Regular.ttf`, OFL — see
  `fonts/JetBrainsMono-OFL.txt`) and passed via `--font.file`, so freeze never
  fetches one over the network (which also makes capture offline and fast). The
  font is embedded into each SVG as base64, so the file renders the same on
  GitHub and crates.io with nothing external to load.
- **The environment is cleared**: `screenshots.sh` unsets every ambient
  `LLMLINT_*` / `ONEHARNESS_*` variable before it captures. The scenes render the
  real binary, which reads those settings ahead of most other layers, so an
  exported one prints straight into a shot — `LLMLINT_ONEHARNESS_BIN` shows up
  verbatim in the `config` scene's effective config — and drifts the hash against
  a baseline CI captured with a clean shell.

The result: identical bytes on every machine and runner — the SVG only changes
when the report's **content or formatting** changes, which is exactly what the
gate should catch.

## Lanes: one per arch, each with its own baseline

screencomp scopes captures per CPU arch (a *lane*). `[capture].arches` declares
**`x86_64` and `arm64`**, each with its own committed
`shots/baseline/<arch>.json`; CI runs one job per lane (`arm64` on
`ubuntu-24.04-arm`).

Both lanes are verified by CI, even though their rendered bytes are identical.

**Re-blessing, on any host:** `just screenshots-bless` rewrites **this host's lane
only** (`screenshots/host-arch.sh` names it — the single place a lane name is derived
from `uname -m`, shared with the capture). Commit it with
`docs/screenshots/`; the identical-bytes contract is what makes that safe, and CI's
job for the *other* lane is the check on it.

## Outputs

The captures (`shots/current/`, gitignored) are regenerated; the committed
artifacts are the digest baseline per arch lane (`shots/baseline/<arch>.json`,
no images) and the README's copies in `docs/screenshots/`.

## The animated demo GIF (`docs/screenshots/demo.gif`)

The SVGs are static; the README **hero** is an animated GIF of the live-progress
view (rules resolving as their judges return, then clearing to the report — see
`docs/design/interactive-progress.md`). `screenshots/demo-gif.py` drives the **real
release binary** against the same `fixture/` for its data (genuine rules/verdicts/
report), then reconstructs the frames the view draws and renders them with the same
**vendored JetBrains Mono font** — Pillow only, no `ttyd`/`ffmpeg`. Unlike the SVGs
it is **not** hash-gated (a GIF isn't byte-reproducible across Pillow versions), so
it is regenerated on demand (`just screenshots-gif`) and committed. Regenerate it
when the live view's format changes (`src/commands/progress.rs`).

## Commands

The `screenshots*` recipes. CI installs `freeze` itself, per runner arch
(`ci-install-freeze.sh`), at the recipe's pin. After an **intended** output
change, `just screenshots-bless` refreshes only **this host's** lane; commit it
with `docs/screenshots/`.

## The strict gate

CI (`fail-on-drift: true`) fails when a capture diverges from the committed
baseline. Ordinary pushes do not run validation or capture commands. Run
`just lint-llm-validate` and the screenshot commands manually when reviewing changes;
CI owns validation and the visual drift gate.

## Changing the screenshots

Editing the report format (`src/domain/report.rs`), the CLI surface, the fixture,
or the scenes in `screenshots/screenshots.sh` will change the SVGs. That is expected —
run `just screenshots-bless` and commit the new baseline + `docs/screenshots/`.
Bumping `freeze-version` or the vendored font reflows every shot; bless once and
keep the two `freeze` version pins in sync (`freeze-version` in the justfile and
`freeze_version` in `screenshots/ci-install-freeze.sh` — a journey here holds them
equal). A reflow changes every lane identically, so one host's bless covers both
baselines.

<!-- llmlint: ignore-block[agents_md_durable_and_terse] the freeze installer's journey list records what the script journeys prove about a tool the gate never installs, so it is kept complete rather than terse -->
## CI's `freeze` installer (`screenshots/ci-install-freeze.sh`)

CI runs the arm64 lane on an arm64 runner, so the capture step must fetch the
`freeze` release matching the **runner's** architecture, and validate it against
digests pinned in this repository. The `ci_install_freeze_*` journeys
(`tests/screenshot_scripts.rs`) drive the real script with real `curl`/`tar`/`install`;
only what a test cannot own is stood in — the runner's CPU (a `uname` ahead of the real one on `PATH`) and
charmbracelet's release server (a local release tree over `file://`, with its own
pin file). They cover every `uname -m` spelling installing the matching asset
(proven by running the installed binary), an architecture freeze does not publish
for, an archive failing its pinned digest, one missing the binary, and the pin
agreeing with the justfile's.
<!-- llmlint: ignore-end[agents_md_durable_and_terse] -->
