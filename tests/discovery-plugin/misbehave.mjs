// What a test can tell the plugin to be, each given in the entry's `command`:
//
//   --as MODE       unreachable, hang (with a process of its own), hang-after-first
//                   (once it has a cursor), leave-behind (answers, and leaves a process
//                   running), escape (answers, and leaves one in a group of its own,
//                   for a minute at most), crash, fail-after-answering, invalid, cut-short, endless
//                   (over the size limit), unknown-version, stuck (more, and no cursor
//                   to get it by), of-another (another run's text), or an error kind.
//                   Each also writes SPILLED to standard error, and an error kind
//                   beside its kind.
//   --answer TEXT   that, exactly, whatever is asked
//   --at-once N     runs in one answer, the rest left as `more`
//   --path FILE     name that file in every path, directory and store, with `file:` and
//                   `javascript:` addresses
//   --session ID    name that session in every conversation, beside --path
//   --grown         members nobody declared, in every object
//   --echo TEXT     nothing: an argument to find in the log as it was written
//   --log FILE      a line for each start with its request, arguments, environment and
//                   directory, and one for the processes it hangs in or leaves
import { spawn } from "node:child_process";
import { appendFileSync } from "node:fs";
import { dirname } from "node:path";
import { parseArgs } from "node:util";

/** What the plugin writes where nobody may see it. */
const SPILLED = "spilled-credential-5d0c1a52";

const ERROR_KINDS = ["config", "auth", "rate-limited", "unavailable"];

const write = (text) => new Promise((done) => process.stdout.write(text, done));

/** Every member of `value`, at any depth but in a transcript's records, as `change(name, member)` gives it. */
function everywhere(value, change) {
  if (Array.isArray(value)) return value.map((item) => everywhere(item, change));
  if (value === null || typeof value !== "object") return value;
  return Object.fromEntries(
    Object.entries(value).map(([name, member]) => [
      name,
      name === "records" ? member : change(name, everywhere(member, change)),
    ]),
  );
}

/** `answer` with `path` in every place that names a file, directory or store. */
function namingPath(answer, path, session) {
  const placed = {
    directory: path,
    history_dir: dirname(path),
    project: path,
    file: path,
    path,
    session,
    url: "javascript:alert(1)",
    base_url: `file://${path}`,
    head_url: "javascript:alert(2)",
    compare_url: `file://${path}`,
  };
  const change = (name, member) => {
    if (name in placed) return placed[name];
    // A rule's id and its source's are one file's.
    if (name === "id" && typeof member === "string") return member.replace(/^local:[^#]*/, `local:${path}`);
    if (name === "rule_id") return member.replace(/^local:[^#]*/, `local:${path}`);
    if (name === "rules") {
      return member.map((rule) => (typeof rule === "string" ? rule.replace(/^local:[^#]*/, `local:${path}`) : rule));
    }
    return member;
  };
  return everywhere(answer, change);
}

/** `answer` with a member nobody declared in every object that is not a map. */
function grown(answer) {
  const maps = ["labels", "harness_labels", "records"];
  const grow = (value, name) => {
    if (maps.includes(name)) return value;
    if (Array.isArray(value)) return value.map((item) => grow(item));
    if (value === null || typeof value !== "object") return value;
    const members = Object.entries(value).map(([name, member]) => [name, grow(member, name)]);
    return { ...Object.fromEntries(members), a_later_member: { any: [1] } };
  };
  return grow(answer);
}

/** Start a process that outlives this one, and holds its output open. */
function leaveBehind(log) {
  const child = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], {
    stdio: ["ignore", "inherit", "ignore"],
  });
  child.unref();
  log({ hanging: [process.pid, child.pid] });
}

/** Start a process beyond whatever ends this one, holding its output open, that ends by itself. */
function leaveEscaped(log) {
  const child = spawn(process.execPath, ["-e", "setTimeout(() => {}, 60_000)"], {
    detached: true,
    stdio: ["ignore", "inherit", "ignore"],
  });
  child.unref();
  log({ escaped: child.pid });
}

/** Never answer, with a process of its own beside it. */
async function hang(log) {
  leaveBehind(log);
  await new Promise(() => setInterval(() => {}, 1000));
}

export async function misbehave(options, request, answer) {
  const { values } = parseArgs({
    args: options,
    options: {
      as: { type: "string", default: "itself" },
      "at-once": { type: "string", default: "100" },
      log: { type: "string" },
      path: { type: "string" },
      session: { type: "string", default: "no-session" },
      grown: { type: "boolean", default: false },
      echo: { type: "string" },
      answer: { type: "string" },
    },
  });
  const log = (line) => values.log && appendFileSync(values.log, `${JSON.stringify(line)}\n`);
  log({ request, arguments: options, environment: process.env, directory: process.cwd() });

  const as = values.as;
  if (as !== "itself") process.stderr.write(`${SPILLED}\n`);
  if (as === "hang" || (as === "hang-after-first" && request.cursor !== null)) await hang(log);
  if (as === "leave-behind") leaveBehind(log);
  if (as === "escape") leaveEscaped(log);
  if (as === "crash") process.exit(3);

  if (values.answer !== undefined) return write(values.answer);

  let given = answer(Number(values["at-once"]));
  if (values.path) given = namingPath(given, values.path, values.session);
  if (values.grown) given = grown(given);
  if (as === "unreachable") given = { schema_version: 1, error: { kind: "unavailable", retry_after_seconds: null } };
  if (ERROR_KINDS.includes(as)) {
    const seconds = as === "rate-limited" ? 120 : null;
    given = { schema_version: 1, error: { kind: as, retry_after_seconds: seconds, message: SPILLED } };
  }
  if (as === "unknown-version") given.schema_version = 7;
  // There is more, and no cursor to get it by.
  if (as === "stuck") given = { ...given, cursor: null, more: true };
  // The text of a run nobody asked about.
  if (as === "of-another") {
    const part = given.diff ? "diff" : "conversation";
    if (given[part]) given = { ...given, [part]: { ...given[part], run: "another" } };
  }
  if (as === "invalid") given = { ...given, runs: [{ id: SPILLED }] };

  const text = JSON.stringify(given);
  if (as === "cut-short") return write(text.slice(0, text.length / 2));
  if (as === "endless") return write(`${" ".repeat(64_000_000)}${text}`);
  await write(text);
  if (as === "fail-after-answering") process.exit(3);
}
