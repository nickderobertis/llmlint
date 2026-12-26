// A discovery plugin for llmlint: gives the runs, rules and transcripts kept as
// documents in a folder. Run by `bun` or `node`, with the folder as its argument.
//
//   runs/*.json           each a `history-run`; its file sorts by when it ran
//   rule-sets/*.json      each a `rule-set`: the rules of a repository, judged or not
//   diffs/*.json          each a `history-diff`
//   conversations/*.json  each a `history-conversation`
//
// `llmlint schema <name>` prints what each of those, a request and an answer hold.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const [folder, ...options] = process.argv.slice(2);
const VERSION = 1;
const RUNS_AT_ONCE = 100;

const files = (kind) => readdirSync(join(folder, kind)).sort();
const read = (kind, file) => JSON.parse(readFileSync(join(folder, kind, file), "utf8"));

// The cursor is this program's own: the last run given. llmlint keeps it with the
// answer it came in, and hands it back to get only what is newer.
function discover({ cursor }, atOnce) {
  const newer = files("runs").filter((file) => cursor === null || file > cursor);
  const given = newer.slice(0, atOnce);
  return {
    runs: given.map((file) => read("runs", file)),
    // A repository's rules replace those given before, so they are always sent whole.
    rule_sets: files("rule-sets").map((file) => read("rule-sets", file)),
    cursor: given.at(-1) ?? cursor,
    more: newer.length > given.length,
  };
}

// The text behind one run is large and rarely wanted, so it is given when asked for.
function readPart({ run, what, index }) {
  const kind = what === "diff" ? "diffs" : "conversations";
  const parts = files(kind).map((file) => read(kind, file));
  const part = parts.find((part) => part.run === run && (what === "diff" || part.index === index));
  return part ? { [what]: part } : { error: { kind: "unavailable", retry_after_seconds: null } };
}

// What `llmlint schema discovery-request` allows, and nothing else.
function isRequest(request) {
  if (request?.schema_version !== VERSION) return false;
  const { request: kind, cursor, run, what, index } = request;
  if (kind === "discover") return cursor === null || (typeof cursor === "string" && /\S/.test(cursor));
  if (kind !== "read" || typeof run !== "string" || !/^\S+$/.test(run)) return false;
  if (what === "diff") return index === null;
  return what === "conversation" && Number.isInteger(index) && index >= 0 && index < 2 ** 32;
}

function answer(request, atOnce = RUNS_AT_ONCE) {
  if (!isRequest(request)) return { error: { kind: "config", retry_after_seconds: null } };
  return request.request === "discover" ? discover(request, atOnce) : readPart(request);
}

let request = "";
for await (const chunk of process.stdin) request += chunk;
request = JSON.parse(request);

if (options.length === 0) {
  process.stdout.write(JSON.stringify({ schema_version: VERSION, ...answer(request) }));
} else {
  // Options are for llmlint's own tests: they make it slow, broken or hostile.
  const { misbehave } = await import("./misbehave.mjs");
  await misbehave(options, request, (atOnce) => ({ schema_version: VERSION, ...answer(request, atOnce) }));
}
