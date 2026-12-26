// Report one of this project's budget figures from the telemetry `history-scale:test`
// records, with what it is made of as the detail.
import { readFileSync } from 'node:fs';
import { report } from '@onebudgetspec/sdk';

const USAGE = 'usage: history.mjs --telemetry PATH --metric kb-per-run|query-seconds';
const [telemetryFlag, path, metricFlag, metric, ...rest] = process.argv.slice(2);
const METRICS = {
  'kb-per-run': ({ disk }) => [disk?.kb_per_run, disk?.parts],
  'query-seconds': ({ queries }) => [queries?.slowest, queries?.questions],
};
if (telemetryFlag !== '--telemetry' || !path || metricFlag !== '--metric' || !Object.hasOwn(METRICS, metric ?? '') || rest.length) throw new Error(USAGE);

const telemetry = JSON.parse(readFileSync(path, 'utf8'));
const again = `rerun history-scale:test (scripts/nx run history-scale:test)`;
if (telemetry.schema_version !== 1) throw new Error(`${path} is not telemetry this reads; ${again}`);
const [value, parts] = METRICS[metric](telemetry);
const figures = Object.values(parts ?? {});
if (![value, ...figures].every((n) => Number.isFinite(n) && n > 0) || figures.length === 0) throw new Error(`${path} holds no ${metric}; ${again}`);
report(value, JSON.stringify(parts));
