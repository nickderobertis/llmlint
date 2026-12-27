# llmlint-ui/AGENTS.md — the llmlint-ui, llmlint-ui-api, llmlint-ui-recorded, llmlint-ui-packaging, ui-explorer and llmlint-ui-explorer-e2e projects

The page over both tools' histories and the API behind it: a crate (lib `llmlint_ui`,
bin `llmlint-ui`) in its **own Cargo workspace**, the page it serves (`apps/explorer`), and
the component library that page is made of (`packages/`, with its own AGENTS.md).

## Constraints the code holds

- **It links no onevcs, no git2 and no llmlint-test, by any path**: cargo refuses a build
  with two libgit2s, so a linked one would keep the router out of any server on another
  version. Links and suite runs come from those programs. Every other requirement in
  `Cargo.toml` is as wide as `tests/packaging` proves: it builds a server at the lowest.
- **An answer is the tool's own document, unchanged.** Add a question or a filter to
  llmlint or llmlint-test first; here it is a route, a method and nothing else. What the
  words llmlint-test ends with mean is told apart in one place (`suites.rs`'s `refusal`),
  and `tests/api` holds the built llmlint-test to them.
- **Nothing waits for another program but the part that shows it.** Links: rows go out
  after 100 ms and the batch goes on. llmlint-test: only its own routes. Discovery plugins:
  a refresh runs behind an answer. Keep each new wait on that side of the line.
- **What it starts, it ends** (`process.rs`), with whatever that started: llmlint-test
  starts plugins in groups of their own, so they are looked up before it is ended.
- **No cargo command here is `--locked`.** The lockfile names llmlint's own version, which
  llmlint's release PR moves and release-plz does not write here; `release/lock.mjs` (the
  `lint` target) holds the rest of it.
- **The page is built into the program** from `page/dist` by `build.rs`; without it the
  program still serves the API and says what is missing. `just ui` builds both and serves
  your own history.

## Releasing

The crate, the wheel and `@llmlint/ui` go out with llmlint at its version, after its own
packages and the SDKs: `release/stage.mjs` stamps the version that `Cargo.toml` here leaves
at `0.0.0`. Cargo packages none of these files in llmlint, so **after changing any file that
ships, run `node llmlint-ui/release/inputs.mjs`** and commit `ui-release-inputs.sha256`:
that digest is what makes a change to the UI alone lead to a release. `MIN_LLMLINT_TEST`
(`suites.rs`) moves only when what is read here is newer.

## Suites

- `tests/recorded/record.mjs` records one made-up machine with the built programs, for both
  suites below. It must not sit under a directory holding an `llmlint.yml`: llmlint
  discovers configs upward.
- `tests/api`: every route, the mounted router and the library beside both command lines,
  and what a machine can lack. Its `stand-in` is any onevcs or llmlint-test no release can be
  made to be. Its `coverage` holds `src/` to 95% lines, apart from every other union.
- `apps/explorer-e2e`: journeys in a real browser, then `scale.ts`, which times each page
  for the budget. Optimized programs in `target/history-scale`, shared with `history-scale`.
- `tests/packaging`: the three packages as published, reading PyPI and crates.io, and offline
  (`refusals.test.mjs`) what `release/stage.mjs` and `smoke-ui.sh` must refuse.
