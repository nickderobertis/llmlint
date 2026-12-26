// The reporter as a budget's command runs it: each figure from good telemetry, and
// a refusal, never a figure, from telemetry that holds none.
import { afterAll, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const dir = mkdtempSync(join(tmpdir(), "history-budget-"));
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const TELEMETRY = {
  schema_version: 1,
  disk: { runs: 2, kb_per_run: 70, parts: { records: 40, rule_texts: 1, patches: 28, index: 1 } },
  queries: { slowest: 0.4, questions: { runs: 0.1, rule: 0.4 } },
};

function run(telemetry, metric) {
  const path = join(dir, "telemetry.json");
  const result = join(dir, "result.json");
  rmSync(result, { force: true });
  writeFileSync(path, JSON.stringify(telemetry));
  const r = spawnSync("node", [join(import.meta.dir, "history.mjs"), "--telemetry", path, "--metric", metric], {
    encoding: "utf8",
    env: { ...process.env, ONEBUDGETSPEC_RESULT: result },
  });
  return { status: r.status, stderr: r.stderr, result: r.status === 0 ? JSON.parse(readFileSync(result, "utf8")) : null };
}

test("each figure is reported with what it is made of", () => {
  const disk = run(TELEMETRY, "kb-per-run").result;
  expect(disk.value).toBe(70);
  expect(JSON.parse(disk.detail)).toEqual(TELEMETRY.disk.parts);
  const queries = run(TELEMETRY, "query-seconds").result;
  expect(queries.value).toBe(0.4);
  expect(JSON.parse(queries.detail)).toEqual(TELEMETRY.queries.questions);
});

test("telemetry without the figure is refused, naming how to record it", () => {
  for (const broken of [{ ...TELEMETRY, schema_version: 2 }, { schema_version: 1 }, { ...TELEMETRY, disk: { kb_per_run: 0, parts: {} } }]) {
    const r = run(broken, "kb-per-run");
    expect(r.status).not.toBe(0);
    expect(r.stderr).toContain("rerun history-scale:test");
  }
  expect(run(TELEMETRY, "another").stderr).toContain("usage:");
});
