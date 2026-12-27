// The reporter as the budget's command runs it: the slowest page from good telemetry, and a
// refusal, never a figure, from telemetry that leaves a page out.
import { afterAll, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const dir = mkdtempSync(join(tmpdir(), "explorer-budget-"));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const PAGES = JSON.parse(readFileSync(join(import.meta.dir, "pages.json"), "utf8"));
const telemetry = (change = {}) => {
  const pages = Object.fromEntries(PAGES.map((name) => [name, { ready: 0.25, server: 0.1 }]));
  return { schema_version: 1, pages: { ...pages, "one rule": { ready: 0.61239, server: 0.3 }, ...change } };
};

function run(given, metric = "page-ready") {
  const path = join(dir, "telemetry.json");
  const result = join(dir, "result.json");
  rmSync(result, { force: true });
  writeFileSync(path, JSON.stringify(given));
  const command = [join(import.meta.dir, "explorer.mjs"), "--telemetry", path, "--metric", metric];
  const env = { ...process.env, ONEBUDGETSPEC_RESULT: result };
  const { status, stderr } = spawnSync("node", command, { encoding: "utf8", env });
  return { status, stderr, result: status === 0 ? JSON.parse(readFileSync(result, "utf8")) : null };
}

test("the slowest page is the figure, with every page's parts beside it", () => {
  const { result } = run(telemetry());
  expect(result.value).toBe(0.612);
  expect(JSON.parse(result.detail)["one rule"]).toEqual({ ready: 0.612, server: 0.3 });
  expect(Object.keys(JSON.parse(result.detail))).toEqual(PAGES);
});

test("telemetry without a page's time is refused, naming the page and how to record it", () => {
  for (const broken of [
    { ...telemetry(), schema_version: 2 },
    telemetry({ storage: undefined }),
    { schema_version: 1 },
  ]) {
    const { status, stderr } = run(broken);
    expect(status).not.toBe(0);
    expect(stderr).toContain("rerun llmlint-ui-explorer-e2e:test");
  }
  for (const ready of [0, "0.25"]) {
    expect(run(telemetry({ storage: { ready } })).stderr).toContain("holds no time for storage");
  }
  const damaged = run(telemetry({ storage: { ready: 0.25, server: "soon" } }));
  expect(damaged.stderr).toContain("something other than numbers for storage");
  expect(run(telemetry(), "another").stderr).toContain("usage:");
});
