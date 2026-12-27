import { cpSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import type { TestLint } from "@llmlint/test-sdk/types";
import { type Asked, type Asker, commandLine, run, sdk } from "@llmlint/typescript-tools";

export const ROOT = resolve(import.meta.dir, "../../..");
const EXE = process.platform === "win32" ? ".exe" : "";
const built = (name: string) => join(ROOT, "target/debug", name + EXE);
export const LLMLINT = built("llmlint");
export const LLMLINT_TEST = built("llmlint-test");

/** The command behind each function every SDK has. */
export const COMMANDS = {
  rule_examples: ["examples"],
  test_suites: ["history", "suites"],
  test_suite: ["history", "suite"],
  test_cases: ["history", "cases"],
  test_case: ["history", "case"],
  test_evaluations: ["history", "evaluations"],
  test_run: ["history", "run"],
  test_diff: ["history", "diff"],
  test_conversation: ["history", "conversation"],
  test_refresh: ["history", "refresh"],
  test_usage: ["history", "usage"],
  test_prune: ["history", "prune"],
} as const;
export type Name = keyof typeof COMMANDS;

/** What the test discovery plugin has (../discovery-plugin): a judged case of a suite run, its rule and dates that reach it. */
export const THERE = "20260605T140000Z-0b1c2d3e-ffeeddccbbaa998877665544";
export const THEIR_RULE = "github.com/acme/shop/llmlint.yml#small";
export const SINCE = "2000-01-01";

/** The rule this machine's own suite runs, and its lint, judge. */
export const RULE = "github.com/acme/shop/llmlint.yml#money_is_exact";

/** An entry registering the test plugin under one name, told `options`. */
export const plugin = (...options: string[]) => ({
  name: "other-machine",
  command: [
    process.execPath,
    join(ROOT, "llmlint-test/tests/discovery-plugin/plugin.mjs"),
    join(ROOT, "llmlint-test/tests/discovery-plugin/documents"),
    ...options,
  ],
  env: ["PATH"],
});

export type Environment = Record<string, string | undefined>;

/** `asked` as the command line has it: a directory and plugins among the settings, and the cases of `examples` as its operands. */
export function spelled({ options: { dir, discovery, set, cases, ...options }, ...asked }: Asked): Asked {
  const settings = [set ?? []].flat();
  if (dir !== undefined) settings.push(`history.dir=${dir}`);
  if (discovery !== undefined) settings.push(`history.discovery=${JSON.stringify(discovery)}`);
  const operands = [...asked.operands, ...([cases ?? []].flat() as string[])]; // As every case here gives them.
  return { ...asked, operands, options: settings.length > 0 ? { ...options, set: settings } : options };
}

/** The drivers of an SDK in each language that has one of both tools. */
export const DRIVERS = {
  TypeScript: (module: string) => [process.execPath, join(ROOT, "tools/typescript/src/driver.ts"), join(ROOT, module)],
  Python: (module: string) => [
    ...[process.execPath, join(ROOT, "tools/python/uv.mjs"), "run", "python", "-m", "sdk_tools.driver"],
    module,
  ],
  Rust: (program: string) => [built(program)],
};

const stopping = <Sdk extends Asker & { stop(): void }>(sdks: readonly Sdk[]) => ({
  sdks,
  stop: () => {
    for (const each of sdks) each.stop();
  },
});

/** The command line and llmlint-test's SDK in each language, all started with `env`. */
export function askers(env: Environment) {
  const started = { ...env, LLMLINT_TEST_BIN: LLMLINT_TEST };
  const cli = commandLine(LLMLINT_TEST, COMMANDS, env);
  return {
    cli: { ...cli, ask: (asked: Asked) => cli.ask(spelled(asked)) },
    ...stopping([
      sdk("TypeScript", DRIVERS.TypeScript("llmlint-test/sdks/typescript/src/index.ts"), started),
      sdk("Python", DRIVERS.Python("llmlint_test_sdk"), started),
      sdk("Rust", DRIVERS.Rust("llmlint-test-rust-sdk-driver"), env),
    ]),
  };
}

/** llmlint's own SDK in the same languages, in the same order. */
export function llmlintAskers(env: Environment) {
  const started = { ...env, LLMLINT_BIN: LLMLINT };
  return stopping([
    sdk("TypeScript", DRIVERS.TypeScript("sdks/typescript/src/index.ts"), started),
    sdk("Python", DRIVERS.Python("llmlint_sdk"), started),
    sdk("Rust", DRIVERS.Rust("llmlint-rust-sdk-driver"), env),
  ]);
}

const SHOP = `version: 1
files:
  include: ["src/**"]
rules:
  - name: money_is_exact
    description: Money is counted in whole cents, never in a float.
    rationale: true
  - name: names_are_words
    description: Every name is made of words a reader knows.
`;

const NOTES = `version: 1
rules:
  - name: links_resolve
    description: Every link in a note leads somewhere.
`;

const expecting = (name: string, [commit, base]: Commit, rule: string, result: "pass" | "fail") =>
  `  - name: ${name}\n    commit: ${commit}\n    base: ${base}\n    expect:\n      - { rule: ${rule}, result: ${result} }\n`;
type Commit = readonly [id: string, base: string];

/** One machine, whose suite runs and one lint were really recorded. */
export async function machine() {
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), "llmlint-test-sdks-")));
  const at = (...path: string[]) => join(root, ...path);
  const history = at("history");
  const sessions = at("sessions");
  const inherited = Object.entries(process.env).filter(([name]) => !/^(LLMLINT|ONEHARNESS|GIT|XDG)_/.test(name));
  const env: Environment = {
    ...Object.fromEntries(inherited),
    HOME: at("home"),
    USERPROFILE: at("home"),
    GIT_CONFIG_NOSYSTEM: "1",
    LLMLINT_ONEHARNESS_BIN: built("llmlint-mock-oneharness"),
    LLMLINT_HISTORY_DIR: at("lints"),
    LLMLINT_TEST_LLMLINT__BIN: LLMLINT,
    LLMLINT_TEST_JUDGE__ONEHARNESS_BIN: built("llmlint-mock-oneharness"),
  };
  mkdirSync(at("home"));

  async function git(folder: string, ...args: string[]): Promise<string> {
    const { code, stdout, stderr } = await run("git", args, env, folder);
    if (code !== 0) throw new Error(`git ${args.join(" ")}: ${stderr}`);
    return stdout.trim();
  }

  function write(folder: string, files: Readonly<Record<string, string>>) {
    for (const [name, text] of Object.entries(files)) {
      mkdirSync(join(folder, name, ".."), { recursive: true });
      writeFileSync(join(folder, name), text);
    }
  }

  /** Commits `files`, and gives the commit with its parent. */
  async function commit(folder: string, subject: string, files: Readonly<Record<string, string>>): Promise<Commit> {
    write(folder, files);
    await git(folder, "add", ".");
    await git(folder, "-c", "user.name=judge", "-c", "user.email=judge@example.com", "commit", "-qm", subject);
    const [id = "", base = ""] = (await git(folder, "rev-list", "--parents", "-n", "1", "HEAD")).split(" ");
    return [id, base];
  }

  async function repository(name: string, files: Readonly<Record<string, string>>): Promise<string> {
    const folder = at(name);
    mkdirSync(folder);
    await git(folder, "init", "-q", "-b", "main");
    await git(folder, "remote", "add", "origin", `https://github.com/acme/${name}`);
    await commit(folder, `Begin the ${name}`, files);
    return folder;
  }

  const verdicts = (given: object) => {
    writeFileSync(at("verdicts.json"), JSON.stringify(given));
    return { ...env, LLMLINT_MOCK_VERDICTS: at("verdicts.json") };
  };

  /** Runs one case of the suite in `folder`, judged as `given` says, and gives the suite run's id. */
  async function suite(folder: string, name: string, given: object, more: Environment = {}): Promise<string> {
    const args = ["run", name, "--set", `history.dir=${history}`, "--format", "json"];
    const { stdout, stderr } = await run(LLMLINT_TEST, args, { ...verdicts(given), ...more }, folder);
    const id: unknown = JSON.parse(stdout || "{}").history_id;
    if (typeof id !== "string") throw new Error(`the suite run of ${name} was not kept: ${stderr}`);
    return id;
  }

  const shop = await repository("shop", { "llmlint.yml": SHOP, "src/total.rs": "fn total() {}\n" });
  const cents = await commit(shop, "Count the total in cents", { "src/total.rs": "fn total() -> u64 { 10 }\n" });
  const float = await commit(shop, "Add up prices", { "src/total.rs": "fn total() -> f64 { 0.1 }\n" });
  const lost = "0123456789abcdef0123456789abcdef01234567";
  write(shop, {
    "llmlint-tests/cases.yaml": `schema_version: 1\ncases:\n${expecting("cents", cents, "money_is_exact", "pass")}${expecting("float-price", float, "money_is_exact", "fail")}`,
    "gone/llmlint-test.yaml": "cases: [cases.yaml]\n",
    "gone/cases.yaml": `schema_version: 1\ncases:\n${expecting("gone", [lost, lost], "money_is_exact", "fail")}${expecting("kept", float, "money_is_exact", "fail")}`,
  });
  const notes = await repository("notes", { "llmlint.yml": NOTES, "guide.md": "A guide.\n" });
  const linked = await commit(notes, "Link the guide", { "guide.md": "[A guide](guide.html).\n" });
  write(notes, {
    "llmlint-tests/cases.yaml": `schema_version: 1\ncases:\n${expecting("link", linked, "links_resolve", "pass")}`,
  });

  const kept = { LLMLINT_MOCK_HISTORY: sessions };
  const failing = { money_is_exact: { holds: false, rationale: "It adds up a FLOAT." }, names_are_words: true };
  const passing = { money_is_exact: { holds: true, rationale: "It counts cents." }, names_are_words: true };
  // One case twice, and as expected only the first time.
  const before = await suite(shop, "cents", passing, kept);
  const wrong = await suite(shop, "cents", failing, kept);
  const right = await suite(shop, "float-price", failing, kept);
  const unkept = await suite(notes, "link", { links_resolve: true });

  /** The oneharness session one suite run's case was judged in. */
  async function session(id: string, name: string): Promise<string> {
    const asked = { function: "test_run", operands: [id, name], options: { dir: history } };
    const answer = await commandLine(LLMLINT_TEST, COMMANDS, env).ask(spelled(asked));
    if ("refused" in answer) throw new Error(`the lint run of ${name} was not given: ${answer.refused}`);
    // The conformance suite holds this command's document to this type.
    const [judged] = (answer.document as TestLint).run?.conversations ?? [];
    if (!judged?.session) throw new Error(`the lint run of ${name} kept no conversation`);
    return judged.session;
  }
  const judge = await session(wrong, "cents");
  // As a person deleting the harness's own record of it does.
  const own = `${await session(right, "float-price")}.jsonl`;
  // In a folder named for the project it judged, as oneharness keeps it.
  const keptAt = readdirSync(sessions, { recursive: true, encoding: "utf8" }).find((path) => basename(path) === own);
  if (!keptAt) throw new Error(`no session ${own} is kept under ${sessions}`);
  rmSync(join(sessions, keptAt));

  // The same rule in real work, for llmlint's own history.
  writeFileSync(join(shop, "src/total.rs"), "fn total() -> f64 { 0.2 }\n");
  const linted = await run(LLMLINT, ["--diff", "--format", "json"], { ...verdicts(failing), ...kept }, shop);
  if (!JSON.parse(linted.stdout || "{}").history_id) throw new Error(`the lint was not recorded: ${linted.stderr}`);
  cpSync(history, at("pristine"), { recursive: true });

  let copies = 0;
  return {
    at,
    env,
    history,
    shop,
    notes,
    suites: { before, wrong, right, unkept },
    judge,
    /** The history as it was before any plugin was asked, for one asker to change. */
    copy() {
      copies += 1;
      const folder = at("copies", String(copies));
      cpSync(at("pristine"), folder, { recursive: true });
      return folder;
    },
    /** Writes the user-level settings file, or takes it away. */
    configure(settings?: object) {
      const file = at("home", ".llmlint-test.yaml");
      if (settings) writeFileSync(file, JSON.stringify({ history: settings }));
      else rmSync(file, { force: true });
    },
    remove: () => rmSync(root, { recursive: true, force: true }),
  };
}
export type Machine = Awaited<ReturnType<typeof machine>>;
