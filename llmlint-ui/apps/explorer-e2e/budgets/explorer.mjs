// Report this project's budget figure from the telemetry `llmlint-ui-explorer-e2e:test`
// records, with what each page's time is made of as the detail.
import { readFileSync } from "node:fs";
import { report } from "@onebudgetspec/sdk";

const USAGE = "usage: explorer.mjs --telemetry PATH --metric page-ready";
const [telemetryFlag, path, metricFlag, metric, ...rest] = process.argv.slice(2);
if (telemetryFlag !== "--telemetry" || !path || metricFlag !== "--metric" || metric !== "page-ready" || rest.length) {
  throw new Error(USAGE);
}

// The pages scale.ts opens, which refuses to record any other list.
const PAGES = JSON.parse(readFileSync(new URL("pages.json", import.meta.url), "utf8"));
const again = "rerun llmlint-ui-explorer-e2e:test (scripts/nx run llmlint-ui-explorer-e2e:test)";
const telemetry = JSON.parse(readFileSync(path, "utf8"));
if (telemetry.schema_version !== 1) throw new Error(`${path} is not telemetry this reads; ${again}`);
const measured = telemetry.pages ?? {};
const missing = PAGES.filter((page) => !(Number.isFinite(measured[page]?.ready) && measured[page].ready > 0));
if (missing.length > 0) throw new Error(`${path} holds no time for ${missing.join(", ")}; ${again}`);
const damaged = Object.keys(measured).filter((page) => !Object.values(measured[page]).every(Number.isFinite));
if (damaged.length > 0)
  throw new Error(`${path} holds something other than numbers for ${damaged.join(", ")}; ${again}`);

const round = (value) => Math.round(value * 1000) / 1000;
const figures = Object.values(measured).map(({ ready }) => ready);
const detail = Object.fromEntries(
  Object.entries(measured).map(([page, parts]) => [
    page,
    Object.fromEntries(Object.entries(parts).map(([part, value]) => [part, round(value)])),
  ]),
);
report(round(Math.max(...figures)), JSON.stringify(detail));
