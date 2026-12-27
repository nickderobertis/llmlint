# .github/AGENTS.md — the ci-workflows project

The GitHub Actions workflows, the CI-only script beside them
(`scripts/ci-gate.sh`), and the tests that hold them (`tests/workflows.rs`, the
drift gates; `tests/ci_gate.rs`, the routing and release-verdict journeys;
`tests/publish.rs`, the crate publish step). Its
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

## Budget results (`budget-results`)

The collector is never a required check: it runs no budget and fails on none, so
no merge should wait for it. Pushes to main collect in their own workflow,
because ci.yml's concurrency cancels a push's run when the next push lands and
would drop that commit from the history. `tests/policy.test.mjs` holds the list
of what each budget saves and who uploads it; a new budgets file starts there.

## Release publishing

The UI's jobs (`build-ui*`, `llmlint-published`, `publish-ui-*`, `verify-ui-*`) come after
all of llmlint's and the SDKs', and none of those may need one: `tests/graph.test.mjs` fails
each in turn and holds the rest to being published. Its Mac wheel is built in llmlint's one
Mac job, by steps that cannot fail it; `publish-ui-pypi` counts the wheels instead.

release-plz needs the `RELEASE_PLZ_TOKEN` PAT (a `GITHUB_TOKEN` tag would not
retrigger release.yml); the workflow no-ops until the secret exists.

- **crates.io**: `publish-crate` self-activates on the `CARGO_REGISTRY_TOKEN`
  secret and depends on the `verdict` job only, never on the binary `upload`
  matrix, so a flaky platform upload and the immutable crate publish never block
  each other. Its step (`scripts/publish-crate.sh`) publishes only a version
  crates.io lacks, so a re-run after a successful publish succeeds; any other
  registry answer or publish failure fails it (`tests/publish.rs` drives the
  real step against a stand-in registry). `verify-crate` installs the published
  version from the registry: a failure there means a broken release, not a
  blocked publish.
- **PyPI** (`llmlint-cli`; PyPI rejected `llmlint`): its dependency on
  `oneharness-cli` mirrors `oneharness::MIN_VERSION`, so bump both together.
  `build-wheels` runs unconditioned, so a packaging break reddens a release before
  publishing is activated. Publishing gates on the `PYPI_PUBLISH` repository
  variable, not a secret, because Trusted Publishing is keyless. It uploads with
  `skip-existing`, so a re-run skips the wheels PyPI already holds. Version and
  metadata stay single-sourced from `Cargo.toml`; release-plz is the only version
  driver. Both workflows' `verify-pypi` wait on pip itself resolving the version
  (`scripts/pypi-install.sh`), never on PyPI's JSON API, which can list a
  version before the simple index pip reads does.
- **npm** (`@llmlint/cli`, `@llmlint/test`): authenticates with the
  `NPM_TOKEN` secret, not Trusted Publishing, because npm configures a trusted
  publisher only on a package that already exists; move once each has
  released. `publish-npm` self-activates on that secret, like crates.io, and
  publishes with provenance. `@llmlint/test` may release before a satisfying
  `@llmlint/cli` exists (release-plz merges each release PR independently), so
  its publish ends unpublished rather than failing, and release.yml's
  `dispatch-test-npm` completes it after `@llmlint/cli` verifies; neither
  workflow ever publishes the other's packages. A dispatched run builds from
  its tag's own `npm/`, so the recovery skips any llmlint-test release older
  than `firstNpmRelease` (`npm/packages.mjs`), whose tooling cannot build it.
- **The SDKs** (`@llmlint/sdk` and `llmlint-sdk`, `@llmlint/test-sdk` and
  `llmlint-test-sdk`) follow the program each needs onto its registry, in that tool's
  own workflow: `publish-sdk-npm` and `publish-sdk-pypi` wait for that package's
  publish and verification, so a release never leaves an SDK that cannot be
  installed. The npm recovery's dispatch publishes `@llmlint/test-sdk` too. The
  wheels upload with the `PYPI_TOKEN` secret, because PyPI takes
  a trusted publisher only for a project it already has; without it the publish is
  skipped with a notice. Both publishes skip what the registry holds, so re-running
  the release completes a partial one.
- **llmlint-test** releases apart from llmlint, from the same repository: its
  own release-plz run, tags and workflow, never touching llmlint's. It has no
  sweep verdict: its release PR runs the affected tier, as nothing of
  llmlint's ships with it.
- **Signing**: each archive's Sigstore bundle ships as a release asset, not only
  through GitHub's attestation API, because that is what lets `install.sh` verify
  a mirror's archive offline against a root the mirror does not control.
  `verify-attestation` runs `install.sh`'s exact verifier commands against a
  just-published archive, so a flag or predicate drift reddens the release instead
  of silently dropping users to the checksum fallback. The attestation
  `subject-path` names the upload action's archive, so keep the matrix `ext` in
  step with the targets.
