// Targets that must run alone, asked of Nx's resolved project configuration (the
// one `just check` schedules from): pool-maintenance-budget's budgets-host builds,
// lists, backdates and prunes the shared target/, so a task compiling into it at
// the same time vanishes files from the measurement's listings, skews its
// before/after comparison and its timing, and can lose entries to the pruner.
// llmlint-test's budgets time a wall-clock `llmlint-test check`, which a test
// suite running beside it slows to twice its figure, and history-scale's test times
// llmlint's answers as llmlint-ui-explorer-e2e's does its pages. Nx's `"parallelism": false`
// keeps every other task off the runner meanwhile.
import { expect, setDefaultTimeout, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { resolve } from "node:path";

const REPO = resolve(import.meta.dir, "../..");
setDefaultTimeout(120_000);

function target(project, name) {
  const r = spawnSync("bash", ["scripts/nx", "show", "project", project, "--json"], { encoding: "utf8", cwd: REPO });
  if (r.error) throw r.error;
  if (r.status !== 0) throw new Error(`nx show project ${project} failed: ${r.stderr}`);
  const config = JSON.parse(r.stdout).targets?.[name];
  if (!config) throw new Error(`${project} has no ${name} target`);
  return config;
}

test("the pool-maintenance budget's measurement runs alone, never beside a task building into target/", () => {
  expect(target("pool-maintenance-budget", "budgets-host").parallelism).toBe(false);
});

test("llmlint-test's wall-clock budget runs alone, never beside a test suite contending for the host", () => {
  expect(target("llmlint-test", "budgets").parallelism).toBe(false);
});

test("history-scale's wall-clock measurement runs alone, never beside a test suite contending for the host", () => {
  expect(target("history-scale", "test").parallelism).toBe(false);
});

test("the app's page timing runs alone, never beside a test suite contending for the host", () => {
  expect(target("llmlint-ui-explorer-e2e", "test").parallelism).toBe(false);
});
