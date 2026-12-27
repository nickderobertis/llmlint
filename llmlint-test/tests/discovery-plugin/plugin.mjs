// A discovery plugin for llmlint-test: gives the suite runs, and the lint runs behind
// their cases, kept as documents in a folder. Run by `bun` or `node`, with the folder
// as its argument.
//
//   suites/*.json  each a `test-suite`; its file sorts by when it ran
//   judged/*.json  under the same name, the `evaluations` and `wordings` of that suite
//                  run, as a `test-discovery-answer` holds them
//   lint/*.json    each a `test-lint`: a lint run, its diff or a conversation of it
//
// `llmlint-test schema <name>` prints what each of those, a request and an answer hold.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const [folder, ...options] = process.argv.slice(2);
const VERSION = 1;
const SUITES_AT_ONCE = 100;

const files = (kind) => readdirSync(join(folder, kind)).sort();
const read = (kind, file) => JSON.parse(readFileSync(join(folder, kind, file), "utf8"));

// The cursor is this program's own: the last suite run given. llmlint-test keeps it
// with the answer it came in, and hands it back to get only what is newer.
function discover({ cursor }, atOnce) {
  const newer = files("suites").filter((file) => cursor === null || file > cursor);
  const given = newer.slice(0, atOnce);
  const judged = given.map((file) => read("judged", file));
  return {
    suites: given.map((file) => read("suites", file)),
    evaluations: judged.flatMap(({ evaluations }) => evaluations),
    wordings: judged.flatMap(({ wordings }) => wordings),
    cursor: given.at(-1) ?? cursor,
    more: newer.length > given.length,
  };
}

// A lint run is large and rarely wanted, so it is given when asked for. A document that
// says why there is no conversation says it of each.
function readPart({ suite, case: name, what, index }) {
  const parts = files("lint").map((file) => read("lint", file));
  const lint = parts.find(
    (part) =>
      part.suite === suite && part.case === name && part.what === what && (part.conversation?.index ?? index) === index,
  );
  return lint ? { lint } : { error: { kind: "unavailable", retry_after_seconds: null } };
}

// What `llmlint-test schema test-discovery-request` allows, and nothing else.
function isRequest(request) {
  if (request?.schema_version !== VERSION) return false;
  const { request: kind, cursor, suite, case: name, what, index } = request;
  if (kind === "discover") return cursor === null || (typeof cursor === "string" && /\S/.test(cursor));
  if (kind !== "read" || typeof suite !== "string" || !/^\S+$/.test(suite)) return false;
  if (typeof name !== "string" || !/\S/.test(name)) return false;
  const isIndex = Number.isInteger(index) && index >= 0 && index < 2 ** 32;
  if (what === "conversation") return isIndex;
  return ["run", "diff"].includes(what) && index === null;
}

function answer(request, atOnce = SUITES_AT_ONCE) {
  if (!isRequest(request)) return { error: { kind: "config", retry_after_seconds: null } };
  return request.request === "discover" ? discover(request, atOnce) : readPart(request);
}

let request = "";
for await (const chunk of process.stdin) request += chunk;
request = JSON.parse(request);

if (options.length === 0) {
  process.stdout.write(JSON.stringify({ schema_version: VERSION, ...answer(request) }));
} else {
  // Options are for llmlint-test's own tests: they make it slow, broken or hostile.
  const { misbehave } = await import("./misbehave.mjs");
  await misbehave(options, request, (atOnce) => ({ schema_version: VERSION, ...answer(request, atOnce) }));
}
