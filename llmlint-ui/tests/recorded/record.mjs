// A made-up machine whose history the built programs recorded: `bun record.mjs DIR BIN`
// writes it into DIR with the llmlint, llmlint-test and mock oneharness of BIN, and prints
// what is where as JSON. Both suites of llmlint-ui (tests/api, apps/explorer-e2e) ask it.
//
// Three repositories, each a real checkout with a hosted `origin`:
//
//   acme/shared-rules  declares errors_say, docs_hold and never_selected for the others
//   acme/shop          uses them beside money_is_exact, and tests errors_say with cases
//   acme/billing       uses them beside another money_is_exact
import { execFileSync } from "node:child_process";
import { mkdirSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const EXE = process.platform === "win32" ? ".exe" : "";

const [directory, bin] = process.argv.slice(2);
if (!directory || !bin) {
  process.stderr.write("usage: bun record.mjs DIR BIN\n");
  process.exit(2);
}
mkdirSync(directory, { recursive: true });
// As the programs spell it: macOS keeps its temporary folder behind a link.
const root = realpathSync.native(directory);
const at = (...path) => join(root, ...path);
const built = (name) => join(resolve(bin), name + EXE);

const HOME = at("home");
const HISTORY = at("history");
const SUITES = at("suites");
const SESSIONS = at("sessions");
mkdirSync(HOME, { recursive: true });

const steering = /^(LLMLINT|ONEHARNESS|GIT|XDG)_/;
const inherited = Object.fromEntries(Object.entries(process.env).filter(([name]) => !steering.test(name)));
const env = {
  ...inherited,
  HOME,
  USERPROFILE: HOME,
  GIT_CONFIG_NOSYSTEM: "1",
  LLMLINT_ONEHARNESS_BIN: built("llmlint-mock-oneharness"),
  LLMLINT_HISTORY_DIR: HISTORY,
  LLMLINT_MOCK_HISTORY: SESSIONS,
  LLMLINT_TEST_HISTORY__DIR: SUITES,
  LLMLINT_TEST_LLMLINT__BIN: built("llmlint"),
  LLMLINT_TEST_JUDGE__ONEHARNESS_BIN: built("llmlint-mock-oneharness"),
};

function run(program, args, cwd, more = {}, codes = [0]) {
  try {
    return execFileSync(program, args, { cwd, env: { ...env, ...more }, encoding: "utf8", stdio: "pipe" });
  } catch (error) {
    if (codes.includes(error.status)) return error.stdout;
    throw new Error(`${program} ${args.join(" ")} in ${cwd}: ${error.stderr || error.message}`);
  }
}

const git = (repository, ...args) => run("git", args, at(repository)).trim();

function write(path, text) {
  mkdirSync(dirname(at(path)), { recursive: true });
  writeFileSync(at(path), text);
}

function commit(repository, message) {
  git(repository, "add", "-A");
  const who = ["-c", "user.name=Robin", "-c", "user.email=robin@example.com", "-c", "commit.gpgsign=false"];
  git(repository, ...who, "commit", "-qm", message);
  // What `origin` holds is what a link can lead to.
  git(repository, "update-ref", "refs/remotes/origin/main", "HEAD");
  return git(repository, "rev-parse", "HEAD");
}

function repository(name, files) {
  mkdirSync(at(name), { recursive: true });
  git(name, "init", "-q", "-b", "main");
  git(name, "config", "core.autocrlf", "false");
  git(name, "remote", "add", "origin", `https://github.com/acme/${name}.git`);
  for (const [path, text] of Object.entries(files)) write(`${name}/${path}`, text);
  return commit(name, "Begin");
}

const verdict = (holds, rationale, line, message, file = "src/total.rs") => ({
  holds,
  rationale,
  violations: holds ? [] : [{ file, line, message }],
});

/** Lint `folder` with `args`, judged as `verdicts` say; the id it is recorded under. */
function lint(folder, args, verdicts, more = {}) {
  write("verdicts.json", JSON.stringify(verdicts));
  const given = { LLMLINT_MOCK_VERDICTS: at("verdicts.json"), ...more };
  const report = JSON.parse(run(built("llmlint"), ["--format", "json", ...args], at(folder), given, [0, 1]));
  if (typeof report.history_id !== "string") throw new Error(`the lint in ${folder} was not recorded`);
  return report.history_id;
}

const RULES = `rules:
  - name: errors_say
    description: An error says what went wrong and what to do next.
    rationale: true
  - name: docs_hold
    description: What the docs say of a changed function still holds.
    relevance: true when a documented function changed.
`;

repository("shared-rules", {
  "rules/shared.yml": `version: "1.2"
${RULES}  - name: never_selected
    description: A migration can be run twice.
    files:
      include: ["migrations/**"]
`,
  "llmlint.yml": `version: 1
files:
  include: ["src/**"]
plugins: [./rules/shared.yml]
`,
  "src/total.rs": "fn total() {}\n",
});

const START = `fn total(cents: &[u64]) -> u64 {
    cents.iter().sum()
}
`;
const FLOAT = `fn total(cents: &[u64]) -> f64 {
    cents.iter().map(|c| *c as f64).sum()
}
`;
const PARSE = `${FLOAT}
fn parse(text: &str) -> Result<u64, String> {
    text.parse().map_err(|_| "bad".to_string())
}
`;
const SAYS = PARSE.replace('"bad".to_string()', 'format!("{text:?} is no amount; give whole cents")');

// Whole, since a case is judged in a snapshot elsewhere.
const SHARED = JSON.stringify(at("shared-rules", "rules", "shared.yml"));

const config = (rule) => `version: 1
files:
  include: ["src/**"]
plugins: [${SHARED}]
rules:
  - name: money_is_exact
    description: ${rule}
`;

const shopStart = repository("shop", {
  "llmlint.yml": `${config("Money is counted in whole cents, never in a float.")}  - name: buttons_have_labels
    description: Every button says what it does.
    files:
      include: ["web/**"]
`,
  "src/total.rs": START,
  // One at a time, so that each case gets the verdict listed for it.
  "llmlint-test.yaml": "max_parallel: 1\n",
});
write("shop/src/total.rs", FLOAT);
const shopFloat = commit("shop", "Total in floats");
write("shop/src/total.rs", PARSE);
const shopParse = commit("shop", "Read an amount");
write("shop/src/total.rs", SAYS);
const shopSays = commit("shop", "Say what is wrong with an amount");

repository("billing", {
  "llmlint.yml": config("An invoice adds up to the cent."),
  "src/total.rs": START,
});
write("billing/src/total.rs", SAYS);
const billingSays = commit("billing", "Read an amount");

const range = (from, to) => ["--diff", "--diff-base", `${from}..${to}`];
const FLOATS = verdict(false, "The total is summed as an f64, which rounds.", 2, "Sum the cents as integers.");
const VAGUE = verdict(false, "The error is the one word `bad`.", 6, "Say what is wrong and what to give.");
const CLEAR = verdict(true, "The error names the text and what to give.");
const EXACT = verdict(true, "No money is counted here.");
const NO_DOCS = { relevant: false, holds: true, rationale: "Nothing documented changed." };

const passing = lint("shop", range(shopFloat, shopSays), {
  errors_say: CLEAR,
  money_is_exact: EXACT,
  docs_hold: NO_DOCS,
});
const failing = lint("shop", [...range(shopStart, shopParse), "--label", "turn=2"], {
  errors_say: VAGUE,
  money_is_exact: FLOATS,
  docs_hold: NO_DOCS,
});
const billing = lint("billing", range("HEAD~1", billingSays), {
  errors_say: CLEAR,
  money_is_exact: verdict(false, "The invoice is an f64.", 1, "Keep the cents."),
  docs_hold: NO_DOCS,
});
const unkept = lint("shared-rules", [], { errors_say: CLEAR, docs_hold: NO_DOCS }, { LLMLINT_MOCK_HISTORY: "" });

const cases = [
  [
    "bare_word",
    shopParse,
    `[{ rule: errors_say, result: fail }, { rule: errors_say, at: { file: src/total.rs, range: 6 } }, { rule: errors_say, rationale: "says that the word alone tells nobody what to give" }]`,
  ],
  [
    "names_the_text",
    shopSays,
    `[{ rule: errors_say, result: pass }, { rule: errors_say, at: { file: src/total.rs, range: 6 } }]`,
  ],
  ["floats_say_nothing", shopFloat, "[{ rule: errors_say, result: pass }]"],
  ["no_such_place", shopFloat, "[{ rule: money_is_exact, at: { file: src/other.rs, range: 1 } }]"],
];
const base = (of) => git("shop", "rev-parse", `${of}^`);
write(
  "shop/llmlint-tests/cases.yaml",
  `schema_version: 1
cases:
${cases
  .map(([name, of, expect]) => `  - name: ${name}\n    commit: ${of}\n    base: ${base(of)}\n    expect: ${expect}\n`)
  .join("")}`,
);

/** Run the suite's `names`, each judge call answered by the next of `replies`; the suite run's id. */
function suite(names, replies) {
  const file = at("replies", `${names.join("-")}.json`);
  write(join("replies", `${names.join("-")}.json`), JSON.stringify(replies));
  const args = ["run", ...names, "--format", "json"];
  const given = { LLMLINT_MOCK_REPLIES: file };
  const report = JSON.parse(run(built("llmlint-test"), args, at("shop"), given, [0, 1]));
  if (typeof report.history_id !== "string") throw new Error("the suite run was not kept");
  return report.history_id;
}

const says = (verdict) => ({ errors_say: { name: "errors_say", ...verdict } });
// The one expectation of the case that only its rationale can decide, by its number.
const met = (number) => ({ [`e${number}`]: { reason: "It does.", met: true } });
const first = suite(["bare_word", "no_such_place"], [says(VAGUE), met(3)]);
const second = suite(
  ["bare_word", "names_the_text", "floats_say_nothing"],
  [says(VAGUE), met(3), says(CLEAR), met(2), says(CLEAR)],
);

process.stdout.write(
  `${JSON.stringify({
    root,
    home: HOME,
    history: HISTORY,
    suites: SUITES,
    sessions: SESSIONS,
    runs: { passing, failing, billing, unkept },
    suite_runs: { first, second },
    commits: { start: shopStart, float: shopFloat, parse: shopParse, says: shopSays },
  })}\n`,
);
