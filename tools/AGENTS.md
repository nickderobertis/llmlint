# tools/AGENTS.md — the workspace project

Repo-level checks over the whole project graph. It depends on no project; its
inputs name what its checks read (every project definition, manifest, tsconfig, shell
script and workflow), so an edit to one of those selects it. Its `lint` and `test` are uncached (about a
second each): they judge the graph's edges, and Nx does not count a change to
another project's `implicitDependencies` as a change to a task's inputs, so a
cached pass could replay over a newly forbidden edge.

- **Boundaries.** `check-project-boundaries.mjs` (this project's `lint`) reads
  every project's `type:*` tag and every edge — each Cargo path dependency between
  members and each Nx `implicitDependencies` entry, held equal to the graph `nx
  graph` resolves — and fails on an edge `project-boundaries.json` disallows, and
  on a Cargo edge Nx does not also know (an affected-detection hole). Change the
  policy file deliberately: its point is that no project the gate always reaches
  (the crate, the plugin contract, the fixture, the tooling) can depend on an
  expensive one, and no expensive project on another.
- **Tests.** `tests/*.test.mjs` (`bun test`) hold the graph to what the gate
  relies on: every shell script and workflow is under some project's checks, the
  shell coverage gate merges exactly the `coverage:shell` projects, and an edit
  selects its owner, its dependents, and the projects that name it as an input.
- **Nested Nx goes through `scripts/nx`.** The checker and these tests compute
  the graph from inside an Nx task; `scripts/nx` is the one place that runs Nx
  with its plugins loaded in-process and no 10-second worker load window (a cold
  Windows runner missed it, and `nx graph` exited with empty stderr). A
  `gate.test.mjs` test fails on any task code or target command that starts Nx
  another way.
- **Supply chain.** `supply-chain` (`cargo deny` + `cargo machete`) needs a
  network advisory DB, so it is outside the gate tiers: `just deps-check` and
  CI's `deny` job run it. The `llmlint-test` project has its own `supply-chain`
  over its own workspace and lockfile.
