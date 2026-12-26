// The `llmlint-plugin-outage-wait-seconds` budget's command: the most seconds llmlint waited for one
// plugin, over the runs the outage journey (plugin_retries.rs) recorded.
//
// No test covers it: one would restate this arithmetic over made-up figures. The budgets target runs
// it over the journey's own recording on every gate, and a recording it cannot read fails it.
//
// Usage: node budgets/plugin-outage.mjs --telemetry PATH --metric wait-seconds   (from tests/e2e)
import { readFileSync } from "node:fs";
import { parseArgs } from "node:util";
import { report } from "@onebudgetspec/sdk";

const SCENARIOS = ["no-retry-after", "retry-after-10"];

function readRuns(path) {
  const { schemaVersion, runs } = JSON.parse(readFileSync(path, "utf8")) ?? {};
  const valid =
    schemaVersion === 1 &&
    Array.isArray(runs) &&
    JSON.stringify(runs.map((run) => run?.scenario)) === JSON.stringify(SCENARIOS) &&
    runs.every(({ waitSeconds: waits }) => Array.isArray(waits) && waits.length > 0 && waits.every((s) => s >= 0));
  if (!valid) throw Error(`${path} does not hold the waits of ${SCENARIOS.join(" and ")}`);
  return runs.map(({ scenario, waitSeconds }) => ({ scenario, seconds: waitSeconds.reduce((sum, s) => sum + s, 0) }));
}

try {
  const { values } = parseArgs({ options: { telemetry: { type: "string" }, metric: { type: "string" } } });
  if (!values.telemetry || values.metric !== "wait-seconds") throw Error("usage: --telemetry PATH --metric wait-seconds");
  const runs = readRuns(values.telemetry);
  report(
    Math.max(...runs.map(({ seconds }) => seconds)),
    runs.map(({ scenario, seconds }) => `${scenario} ${seconds.toFixed(3)} s`).join(", "),
  );
} catch (error) {
  console.error(`plugin-outage: ${error.message}; \`bash scripts/nx run llmlint-e2e:test\` records the waits`);
  process.exit(1);
}
