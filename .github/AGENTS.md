# .github/AGENTS.md — the ci-workflows project

The GitHub Actions workflows, the CI-only script beside them
(`scripts/ci-gate.sh`), and the tests that hold them (`tests/workflows.rs`, the
drift gates; `tests/ci_gate.rs`, the routing and release-verdict journeys). Its
`lint-workflows` target is actionlint over every workflow; its `format` and
`lint` run shfmt and shellcheck over `scripts/` beside cargo fmt and clippy.

- **One routing script.** `scripts/ci-gate.sh tier` decides the tier a CI run
  owes and `scripts/ci-gate.sh verdict` decides whether a release may ship; both
  read the same release-PR prefix and sweep-job list, so what counts as a sweep
  is defined once. The workflows call it, never restate its decisions in
  `if:` expressions. Its journeys feed it real event payloads in a scratch repo
  and answer GitHub's API with a stand-in `gh`; a change to either decision gets
  a journey there.
- **Spell repeated lists out.** Workflows spell out repeated lists rather than
  using YAML anchors/aliases, which actionlint has rejected in trigger filters
  (issue #201).

## Required status-check contexts (`workflows/`)

`PR_CONTEXTS` in `tests/workflows.rs` is the fixed context contract, and it moves
only with AGENTS.md's required-checks list (a journey holds that list to it) and
the branch protection that governance applies. A contract job may be routed off
(skipped reports as passing), so every contract job is a named single job: a
skipped matrix job reports only its unexpanded name, and the drift gate refuses a
matrix contract job with any condition along its `needs` chain. screencomp's
inner `report` job name is known only for the pinned `VISUAL_DOCS_REUSABLE`, so a
pin bump fails until that name is re-confirmed.

## Mac scheduling proofs

`github-workflows` must remain private: its dependencies are proof tooling, not
product dependencies. Keep the reusable workflow fixture tied to the upstream
pin and source hash; a pin change requires reconciling its runner and context
contract. Never accept cached figures after a routing or proof-source edit.

`macos-policy.mjs classify` is the semantic Mac routing authority. A same-repository
`release-plz-` head with only parsed package-version and changelog changes can omit
Mac coverage. That head is the automation identity: only writers can push a
same-repository branch, and the PR author is never checked, because the owner
account opens every PR here and a pinned user id would not port. Forks, a
missing or malformed head repository, dependency edits, unreadable PRs and
unknown events require it; known non-PR events omit it. Protected Mac contexts must report even after prerequisite failures and must
never claim that an authorized omission executed a proof. Only the shared
classifier may authorize an omitted Mac lane.

## Job routing (`ci-route.mjs`)

ci.yml's `policy` job, and the `route` job of live.yml and win-color.yml (the
same steps, held equal by a routing test), run `scripts/ci-gate.sh tier` and then
`ci-route.mjs`, which asks Nx for the projects the change selects (the gate's own
`nx affected --base`, or every project on a sweep) and emits which jobs have work:
the gate, check-portable (`cross`, the Mac lane), the llmlint install jobs, the
Mac lane's packaging and live steps, and the Cargo workspaces `deny` audits. A
job routes on those outputs, never on its own path filter. The Mac carriers
(`macos-result.mjs`) accept a skip only where the route predicted it.
`tests/routing.test.mjs` commits changes to a scratch copy of the checkout, runs
the real policy steps and the jobs' commands through a recording `scripts/nx`, and
asserts the Nx tasks each job reaches; `tests/selection.test.mjs` pins the exact
selections. visual-docs is the one PR job the route does not reach; a second
unrouted job fails the routing test.

## Release publishing

release-plz needs the `RELEASE_PLZ_TOKEN` PAT (a `GITHUB_TOKEN` tag would not
retrigger release.yml); the workflow no-ops until the secret exists.

- **crates.io publish**: `release.yml`'s `publish-crate` job runs
  `cargo publish --locked` whenever the `CARGO_REGISTRY_TOKEN` secret is set (the
  `guard` job gates it). It is gated on the release `verdict` job but independent of
  the binary `upload` matrix, so a flaky per-platform upload never blocks the
  immutable crate publish and vice versa. A `verify-crate` job then polls the
  crates.io sparse index for the new version and `cargo install`s + smoke-tests
  it from the registry — a post-publish sanity check (a failure means a broken
  release, not a blocked publish).
- **PyPI wheels**: maturin `bin` bindings (`pyproject.toml`) wrap the prebuilt
  binary in per-platform wheels (the ruff/uv pattern) so `pip install llmlint-cli`
  is a seconds-fast binary install — the quickest trustworthy path where package
  registries are reachable but github.com is not. The PyPI *package* is
  `llmlint-cli` (PyPI rejected `llmlint` as too similar to an existing project);
  the installed *binary* is still `llmlint` (named by the Cargo bin target). It
  **depends on `oneharness-cli`** (the same prebuilt-wheel pattern for the
  oneharness runtime prerequisite), so one pip install is a complete working
  setup; the dependency floor mirrors `oneharness::MIN_VERSION`
  (`src/io/oneharness.rs`) — bump both together when the floor moves. `build-wheels` in `release.yml`
  mirrors the binary `upload` matrix (manylinux via `PyO3/maturin-action`) and
  runs unconditioned so a packaging break reddens the release even before
  publishing is activated; `publish-pypi` + `verify-pypi` gate on the
  `PYPI_PUBLISH` repository **variable** (Trusted Publishing is keyless, so
  there is no secret whose presence could self-activate it like
  `CARGO_REGISTRY_TOKEN`). One-time setup: create the PyPI project with this
  repo + `release.yml` as its Trusted Publisher, then set `PYPI_PUBLISH=true`.
  Trusted Publishing auto-generates PEP 740 attestations (the same Sigstore
  provenance as the release assets). Name/version/description stay
  single-sourced from `Cargo.toml` (`dynamic = ["version"]`); release-plz
  remains the only version driver.
- **Release signing + mirror-configurable install**: the `upload` job attaches a
  keyless [Sigstore](https://www.sigstore.dev/) build-provenance attestation to
  each archive (`actions/attest-build-provenance`, bound to the GitHub Actions
  OIDC identity — `id-token: write` + `attestations: write`, no secret/key) **and
  publishes the bundle as a release asset** (`llmlint-<tag>-<target>.sigstore.json`,
  from the step's `bundle-path` output). Shipping the bundle — not relying on
  GitHub's attestation API — is what lets `scripts/install.sh`, pointed at a
  release-proxy mirror (`LLMLINT_RELEASE_BASE_URL` / `--base-url`) for the archive,
  verify integrity **offline** against a root the mirror does not control:
  `cosign verify-blob-attestation --new-bundle-format --bundle …` (preferred,
  vendor-neutral, no GitHub API — the trusted digest is the *signed* attestation
  subject, so no checksum file is consulted on this path), else
  `sigstore verify github --offline --repository …` (the official Python client,
  `pip install sigstore` — the registry-only bootstrap for hosts that cannot
  reach github.com at all; repo-pinned rather than workflow-pinned), else
  `gh attestation verify … --bundle …`, else the `.sha256` fetched from an
  independent root (default **canonical GitHub**; `LLMLINT_CHECKSUM_BASE_URL`
  overrides it). The checksum fallback **refuses a mirror-origin checksum**
  (`sum_trusted`): a checksum sharing the archive's mirror origin is no trust root
  — the mirror would serve a matching tampered checksum — so with no verifier and
  no independent checksum root the install aborts rather than trust the mirror to
  vouch for itself. Verification otherwise fails safe: any verifier/tooling error
  falls through to the next root, and it aborts only when nothing independent can
  vouch for the archive (a real tamper is still rejected). The cosign identity is
  pinned to the release workflow (`PROVENANCE_IDENTITY_RE` + `OIDC_ISSUER` +
  `PROVENANCE_TYPE` = SLSA provenance v1, in `install.sh`). The `verify-attestation`
  job in `release.yml` keeps those invocations honest: on every real release it
  installs cosign (`sigstore/cosign-installer`, pinned `>= 2.4.0` for
  `--new-bundle-format`) and sigstore-python (`pip install sigstore`, pinned) and
  runs the **exact** `install.sh` commands against a just-published archive +
  bundle, so a flag/predicate mismatch reddens the release instead of silently
  degrading users to the checksum fallback. The
  attestation `subject-path` names the archive the
  `taiki-e/upload-rust-binary-action` step leaves in the workspace
  (`llmlint-<tag>-<target>.<ext>`), so keep the matrix `ext` in sync with the
  targets when the build matrix changes.
