// What the affected tier selects for an edit, asked of Nx itself (`nx show
// projects --affected --files=…`) over the real project graph: an edit selects
// the project owning the file and every project that depends on it, and nothing
// else. A file landing in the wrong project, or an edge missing from the graph,
// would let a change skip the suites that exercise it while the gate stayed green.
// llmlint: ignore-file[shell_test_tiers_stay_split] these tests are offline and hermetic: they ask Nx's own graph resolution (the gate's orchestrator, installed from bun.lock) about the real workspace and run nothing it selects; the files they read are this project's inputs, so a separate project would be selected by exactly the same edits
import { beforeAll, expect, setDefaultTimeout, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const REPO = resolve(import.meta.dir, "../..");

// Each test spawns Nx several times, and the graph hook resolves the whole
// workspace: bun's 5s default is shorter than one cold Nx start on a Windows
// runner, where the hook timed out before Nx answered.
setDefaultTimeout(120_000);

function nx(args) {
  const r = spawnSync("bash", ["scripts/nx", ...args], { encoding: "utf8", cwd: REPO });
  if (r.error) throw r.error;
  if (r.status !== 0) throw new Error(`nx ${args.join(" ")} failed: ${r.stderr}`);
  return r.stdout;
}

/** The projects the affected tier selects when only `file` changed. */
const affected = (file) => nx(["show", "projects", "--affected", `--files=${file}`, "--json"]).trim();
// The workspace project depends on no project; it is touched by what its checks
// read — every shell script and workflow (its gate tests hold them under shfmt,
// shellcheck and actionlint) and every project definition and manifest.
const andWorkspace = (projects) => [...projects, "workspace"].sort();
const selected = (file) => JSON.parse(affected(file)).sort();

// Every project that depends on `project`, directly or through another,
// read from the graph Nx resolves: who consumes a project.
let dependents;
beforeAll(() => {
  const dir = mkdtempSync(join(tmpdir(), "llmlint-affected-"));
  let deps;
  try {
    const file = join(dir, "graph.json");
    nx(["graph", `--file=${file}`]);
    deps = JSON.parse(readFileSync(file, "utf8")).graph.dependencies;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  dependents = (project) => {
    const seen = new Set([project]);
    for (let grew = true; grew; ) {
      grew = false;
      for (const [source, edges] of Object.entries(deps)) {
        if (!seen.has(source) && edges.some((e) => seen.has(e.target))) {
          seen.add(source);
          grew = true;
        }
      }
    }
    return [...seen].sort();
  };
});

test("an edit to the mock fixture selects it and the suites driving it, not the crate", () => {
  const got = selected("tests/mock-oneharness/src/main.rs");
  expect(got).toEqual(dependents("llmlint-mock-oneharness"));
  expect(got).toContain("llmlint-e2e");
  expect(got).not.toContain("llmlint");
  expect(got).not.toContain("bench");
});

test("an edit to the root crate selects it and every project depending on it", () => {
  const got = selected("src/main.rs");
  expect(got).toEqual(dependents("llmlint"));
  for (const p of ["llmlint-mock-oneharness", "llmlint-e2e", "bench", "repo-tooling", "coverage"]) expect(got).toContain(p);
  expect(got).not.toContain("coverage-driver");
});

test("a change to one tool's documents selects that tool's SDKs, and a source edit neither", () => {
  const sdks = (file) => selected(file).filter((p) => /sdk-(typescript|python)$/.test(p));
  expect(sdks("tests/fixtures/document_schemas/bundle.json")).toEqual(["sdk-python", "sdk-typescript"]);
  expect(sdks("llmlint-test/sdks/documents.json")).toEqual(["llmlint-test-sdk-python", "llmlint-test-sdk-typescript"]);
  expect(sdks("src/history/documents.rs")).toEqual([]);
  expect(sdks("llmlint-test/src/documents.rs")).toEqual([]);
});

test("only an edit to the coverage driver selects its self-tests, and it re-runs the gate", () => {
  const got = selected("tools/coverage/coverage.sh");
  expect(got).toEqual(andWorkspace(dependents("coverage-driver")));
  expect(got).toContain("coverage");
  for (const p of ["llmlint", "llmlint-e2e"]) expect(got).not.toContain(p);
  for (const file of ["src/main.rs", "tests/e2e/main.rs", "tools/coverage/gate/project.json"]) {
    expect(selected(file)).not.toContain("coverage-driver");
  }
});

test("an edit to a shared script or workflow selects exactly its consumers", () => {
  // The Nx wrappers are also read by github-workflows' routing journeys, which
  // run the real gate recipes through them (a named input, not an edge).
  const script = selected("scripts/nx-base.sh");
  expect(script).toEqual(andWorkspace([...dependents("repo-tooling"), "github-workflows"]));
  // github-workflows (the macOS routing and budget proofs) has no edge: its test
  // names every .github file as an input, and Nx counts that as touching it, so
  // a workflow edit selects it beside ci-workflows' consumers and nothing else.
  const workflow = selected(".github/workflows/ci.yml");
  // release-targets reads every workflow too, as a named input rather than an edge.
  expect(workflow).toEqual(andWorkspace([...dependents("ci-workflows"), "github-workflows", "release-targets"]));
  for (const file of ["release-targets.toml", "pyproject.toml", "screencomp.toml"]) expect(selected(file), file).toContain("github-workflows");
  expect(selected("src/main.rs")).not.toContain("github-workflows");
  for (const got of [script, workflow]) {
    for (const p of ["llmlint", "llmlint-mock-oneharness", "llmlint-e2e", "bench"]) expect(got).not.toContain(p);
  }
});

test("an edit to a sourced shell library selects the project of every script sourcing it, and the shell coverage gate", () => {
  // setup-lib.sh is sourced only by repo-tooling's scripts and live-lib.sh only
  // by live's, so each library's own project is every consumer's (gate.test.mjs
  // holds that); the edit must also re-run the merged shell coverage verdict.
  // ci-workflows runs repo-tooling's workflow lint, so names the library as an
  // input rather than taking an edge.
  for (const [lib, project, readers] of [["scripts/setup-lib.sh", "repo-tooling", ["ci-workflows"]], ["tests/live/live-lib.sh", "live", []]]) {
    const got = selected(lib);
    expect(got, lib).toEqual(andWorkspace([...dependents(project), ...readers]));
    expect(got, lib).toContain("shell-coverage");
  }
  // The toolchain wrapper has no consumers by edge (bench and live may depend on
  // no tooling project), but every shell project's lint and test name it as an
  // input (nx.json's shellTools/shellCoverage), and Nx counts that as touching
  // them: an edit to it re-runs every project's shell format, lint and coverage.
  const tools = selected("tools/shell/shell.sh");
  for (const p of ["shell-tools", "repo-tooling", "bench", "screenshots", "ci-workflows", "live", "real-oneharness", "coverage-driver", "shell-coverage"]) {
    expect(tools, p).toContain(p);
  }
  expect(tools).not.toContain("llmlint");
});
