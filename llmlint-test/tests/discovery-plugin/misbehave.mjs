// What a test can tell the plugin to be, each given in the entry's `command`. The
// options and their meanings are those of llmlint's own test plugin, whose
// `misbehave.mjs` does all that is the same whatever a plugin gives. What names
// llmlint-test's documents is here:
//
//   --as invalid     a suite run that is none
//   --as of-another  the lint run of another case
//   --path FILE      name that file in every path, directory and store, with `file:` and
//                    `javascript:` addresses
//   --session ID     name that session in every conversation, beside --path
import { dirname } from "node:path";
import { parseArgs } from "node:util";
import { misbehave as misbehaveInGeneral } from "../../../tests/discovery-plugin/misbehave.mjs";

/** `value` with `change(name, member)` for every member, at any depth but in a transcript's records. */
function everywhere(value, change) {
  if (Array.isArray(value)) return value.map((item) => everywhere(item, change));
  if (value === null || typeof value !== "object") return value;
  const members = Object.entries(value);
  return Object.fromEntries(
    members.map(([name, member]) => [name, name === "records" ? member : change(name, everywhere(member, change))]),
  );
}

/** `answer` with `path` in every place that names a file, directory or store. */
function namingPath(answer, path, session) {
  const own = (id) => id.replace(/^(?:local:|github\.com\/acme\/shop\/llmlint\.yml)[^#]*/, `local:${path}`);
  const placed = {
    directory: path,
    history_dir: dirname(path),
    project: path,
    file: path,
    path,
    files: [path],
    session,
    url: "javascript:alert(1)",
    base_url: `file://${path}`,
    head_url: "javascript:alert(2)",
    compare_url: `file://${path}`,
  };
  return everywhere(answer, (name, member) => {
    // A changed file and the files a rule covers are objects, which hold no one path.
    const isText = name !== "files" || (Array.isArray(member) && typeof member[0] === "string");
    if (name in placed && isText) return placed[name];
    if (["id", "rule_id"].includes(name) && typeof member === "string") return own(member);
    if (name === "rules") return member.map((rule) => (typeof rule === "string" ? own(rule) : rule));
    return member;
  });
}

export async function misbehave(options, request, answer) {
  const { values, tokens } = parseArgs({
    args: options,
    options: { as: { type: "string" }, path: { type: "string" }, session: { type: "string", default: "no-session" } },
    strict: false,
    tokens: true,
  });
  // `--path` is done here, so the general part is not told of it.
  const taken = tokens.filter((token) => ["path", "session"].includes(token.name)).map((token) => token.index);
  const rest = options.filter((_, at) => !taken.includes(at) && !taken.includes(at - 1));
  await misbehaveInGeneral(rest, request, (atOnce) => {
    let given = answer(atOnce);
    if (values.path) given = namingPath(given, values.path, values.session);
    if (values.as === "invalid") given = { ...given, suites: [{ id: "no-suite-run" }] };
    if (values.as === "of-another" && given.lint) given.lint.case = "another";
    return given;
  });
}
