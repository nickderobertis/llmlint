# tests/npm-packaging/AGENTS.md

Journeys for `npm/` (the npm-tooling project), driven the way the release
workflows drive it: real `node` and `npm` against `registry.mjs`, an
in-process stand-in registry.

- **Why a stand-in registry, not a mock**: `npm` itself must resolve, install
  and publish, so wiring (bin links, optionalDependencies, `npx`) is what
  npm really does. Add a registry behaviour (`failNextPublish`, `failRequests`, …) rather than
  calling the scripts' internals.
- **Stand-in binaries and `gh` are Node scripts, not shell**, so they never
  enter the shell coverage floor.
- **Unix-only.** Windows (`.cmd` shims, `npm.cmd`) is proved only by
  release.yml's `verify-npm` lane; keep `npm/` free of POSIX-only paths.
- **Provenance has no offline proof**: a real attestation needs npm's Sigstore
  roots. The offline journeys prove a missing attestation and a failing
  `npm audit signatures` fail verify; the passing path is `verify-npm` on a
  real release.
- **`npm-packaging-e2e` touches the network on purpose** (reason in its
  project.json suppression): oneharness-cli is mirrored at the pinned
  `llmlint-test/oneharness-version` and checked against npm's published
  integrity. It is its own project (`tests/npm-packaging-e2e/`, reusing this
  folder's registry and helpers as inputs) so this project's `test` stays
  offline; it must stay behind its own inputs, never an edge to either crate.
