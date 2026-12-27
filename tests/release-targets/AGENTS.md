# tests/release-targets/AGENTS.md

<!-- llmlint: ignore-block[agents_md_durable_and_terse] the tier's journey list is the only reference for what this out-of-gate tier proves, since no gate run shows it, so it is kept complete rather than terse -->
## Release declaration + probe (`release_targets.rs`)

`release-targets.toml` is parsed by a restatement of the canonical release-target
schema and held to the real release configuration in both directions: the
published set is *derived* from the workflows' publish steps (`cargo publish`,
`pypa/gh-action-pypi-publish`, a publishing `release-plz release`, `node
npm/publish.mjs <key>` or a bare `npm publish`) and the names in the
manifests they publish from (a step's `working-directory`,
release-plz's `--manifest-path`/`--config`, the workflow's maturin build
directory; for npm, `PACKAGES.<key>`'s `template` package.json name and its
`optionalDependencies` as `covers`, versioned from its `cargo` manifest), so llmlint-test's targets are derived from
`release-llmlint-test.yml` and `llmlint-test/`, and an unrecognised registry publish (`pnpm publish`,
`twine upload`, …) fails the gate. The drift check is also driven over the real
release workflows and manifests edited to disagree. `scripts/release-probe.sh` runs for
real, with a cleared environment, against a stand-in registry on localhost
(`LLMLINT_RELEASE_PROBE_{CRATES,PYPI,NPM}_URL`; npm's answer is the `latest`
dist-tag, read at the escaped `/@scope%2fname` path): a served version for each target,
404 → no release yet, error status / refused connection / a stalled connection
(stopped by the probe's own curl timeout) → not answered, planted credentials never sent, and any
identifier but the declared ids → not answered. Unix-only. Two tests need
the network and are `#[ignore]`-d (`just test-release-targets`): the probe
against the live registries, and the restated schema reconciled against onevcs's
canonical implementation (constants, the version-1/2 key sets, rule expressions including the scoped
`@scope/name` form, and that `schema_version = 2` is still in the range it reads).
<!-- llmlint: ignore-end[agents_md_durable_and_terse] -->

## Release asset names (`asset_names.rs`)

`scripts/install.sh` builds each asset name itself, since it runs on a user's
machine. For every released target, the archive, `.sha256` and Sigstore bundle the
real installer fetches must equal what `release.yml` (and the Darwin scripts it
runs) publishes, and `--package llmlint-test` what its own release workflow
publishes: change an asset name in both places at once.

## The line between the tools (`ownership.rs`)

llmlint holds nothing about testing rules. `llmlint-test-names.toml` is the one
list of what belongs to llmlint-test and of the names by which a test could enter
llmlint; the check looks for each in its own place in the built binary's help and
documents, the settings schema, the packed crate, its dependencies, `sdks/`, both
SDKs as they are packed and the README, whose allowed passages the list holds too. A finding means the thing
belongs under `llmlint-test/`: move it there, never the name off the list. Extend
the list when llmlint-test gains a command, a document (a test fails until you
do) or a setting.

## Running

The offline tests are this project's `test` target, in the gate tiers. `just
test-release-targets` runs the two network tests (its `network` target); the
`Release targets` workflow (`.github/workflows/release-targets.yml`) runs it on a
change to what they read and weekly. `release-targets.toml` is the canonical
release-target declaration (schema defined in onevcs's `docs/contract.md`) other
repositories wait on; its target ids and short names (`crate:llmlint`/`crate`,
`pypi:llmlint-cli`/`cli`, `crate:llmlint-test`/`test-crate`,
`pypi:llmlint-test-cli`/`test-cli`, `npm:@llmlint/cli`/`npm`,
`npm:@llmlint/test`/`test-npm`, `npm:@llmlint/sdk`/`sdk-npm`,
`pypi:llmlint-sdk`/`sdk-pypi`, `npm:@llmlint/test-sdk`/`test-sdk-npm`,
`pypi:llmlint-test-sdk`/`test-sdk-pypi`, `crate:llmlint-ui`/`ui-crate`,
`pypi:llmlint-ui-cli`/`ui-cli`, `npm:@llmlint/ui`/`ui-npm`) are named by consumers' plans, so never rename them
unilaterally.
