// The `cross (macos-latest)` / `install (macos-latest)` carriers' verdict, from the
// `needs` the carrier job hands over: `node .github/macos-result.mjs cross|install`.
// GitHub job conclusions are the third-party boundary; never infer success from a
// skip — a skip passes only where the policy job's own route predicted it.
const lane = process.argv[2];
if (process.argv.length !== 3 || !['cross', 'install'].includes(lane)) throw new Error('usage: macos-result.mjs cross|install');
const needs = JSON.parse(process.env.NEEDS_JSON ?? '{}');
const policy = needs.policy;
if (policy?.result !== 'success') throw new Error('policy failed, cancelled or missing');
const out = policy.outputs ?? {};
const flag = (name) => {
  if (!['true', 'false'].includes(out[name])) throw new Error(`missing policy decision ${name}`);
  return out[name] === 'true';
};
const required = flag('macosRequired');
const work = { cross: flag('portable'), install: flag('install'), packaging: flag('packaging'), live: flag('live') };
const gate = flag('gate');
if (needs.gate?.result !== (gate ? 'success' : 'skipped')) throw new Error(`gate ${needs.gate?.result ?? 'missing'}, but the route ${gate ? 'ran' : 'skipped'} it`);
const owed = required && Object.values(work).some(Boolean);
if (owed) {
  if (needs.macos?.result !== 'success') throw new Error('required Mac proof failed, cancelled or missing');
  console.log(work[lane] ? `Mac ${lane} assertions succeeded` : `Mac ${lane} not routed: the change selects none of its projects; the lane's other proofs succeeded`);
} else {
  if (needs.macos?.result !== 'skipped') throw new Error('unexpected Mac result for an omitted lane');
  console.log(required ? 'Mac lane not routed: the change selects none of its projects' : `Mac lane intentionally omitted: ${out.reason}`);
}
