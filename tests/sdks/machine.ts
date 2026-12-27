import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import type { HistoryRun } from "@llmlint/sdk/types";
import { commandLine, run, sdk } from "@llmlint/typescript-tools";

export const ROOT = resolve(import.meta.dir, "../..");
const EXE = process.platform === "win32" ? ".exe" : "";
const built = (name: string) => join(ROOT, "target/debug", name + EXE);
export const LLMLINT = built("llmlint");
const BUNDLE = join(ROOT, "tests/fixtures/document_schemas/bundle.json");

/** The command behind each function every SDK has. */
export const COMMANDS = {
  rule_set: ["rules", "--all"],
  history_overview: ["history", "overview"],
  history_runs: ["history", "runs"],
  history_run: ["history", "run"],
  history_diff: ["history", "diff"],
  history_conversation: ["history", "conversation"],
  history_rules: ["history", "rules"],
  history_rule: ["history", "rule"],
  history_refresh: ["history", "refresh"],
  history_usage: ["history", "usage"],
  history_prune: ["history", "prune"],
} as const;
export type Name = keyof typeof COMMANDS;

/** What the test discovery plugin has (tests/discovery-plugin): a judged run, a rule and dates that reach them. */
export const JUDGED = "20260603T101112Z-0a1b2c3d-00112233445566778899aabb";
export const SHARED_RULE = "github.com/acme/shared-rules/rules/shared.yml#errors_say";
export const SINCE = "2000-01-01";

/** An entry registering the test plugin under one name, told `options`. */
export const plugin = (...options: string[]) => ({
  name: "other-machine",
  command: [
    process.execPath,
    join(ROOT, "tests/discovery-plugin/plugin.mjs"),
    join(ROOT, "tests/discovery-plugin/documents"),
    ...options,
  ],
  env: ["PATH"],
});

type Environment = Record<string, string | undefined>;

/** The command line and the SDK of each language, all started with `env`. */
export function askers(env: Environment) {
  const started = { ...env, LLMLINT_BIN: LLMLINT };
  const python = [process.execPath, join(ROOT, "tools/python/uv.mjs"), "run", "python", "-m", "sdk_tools.driver"];
  const typescript = [process.execPath, join(ROOT, "tools/typescript/src/driver.ts")];
  const sdks = [
    sdk("TypeScript", [...typescript, join(ROOT, "sdks/typescript/src/index.ts")], started),
    sdk("Python", [...python, "llmlint_sdk"], started),
    sdk("Rust", [built("llmlint-rust-sdk-driver")], env),
  ];
  return {
    cli: commandLine(LLMLINT, COMMANDS, env),
    sdks,
    stop: () => {
      for (const each of sdks) each.stop();
    },
  };
}

/** What one rule says of itself for people: a value of every type JSON has. */
export const DOCS = {
  title: "Money is counted in cents",
  examples: [{ before: "19.99", after: 1999 }],
  order: 1.5,
  draft: false,
  replaces: null,
};

const RULES = `rules:
  - name: money_is_exact
    description: Money is counted in whole cents, never in a float.
    metadata:
      docs: ${JSON.stringify(DOCS)}
  - name: names_are_words
    description: Every name is made of words a reader knows.
`;

const NOTES = `rules:
  - name: links_resolve
    description: Every link in a note leads somewhere.
`;

/** One machine, with a few runs of its own that real lints recorded. */
export async function machine() {
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), "llmlint-sdks-")));
  const at = (...path: string[]) => join(root, ...path);
  const history = at("history");
  const sessions = at("sessions");
  const inherited = Object.entries(process.env).filter(([name]) => !/^(LLMLINT|ONEHARNESS|GIT|XDG)_/.test(name));
  const env: Environment = {
    ...Object.fromEntries(inherited),
    HOME: at("home"),
    USERPROFILE: at("home"),
    LLMLINT_ONEHARNESS_BIN: built("llmlint-mock-oneharness"),
  };
  mkdirSync(at("home"));

  async function repository(name: string, config: string): Promise<string> {
    const folder = at(name);
    mkdirSync(join(folder, "src"), { recursive: true });
    writeFileSync(join(folder, "llmlint.yml"), config);
    writeFileSync(join(folder, "src/total.rs"), "fn total() {}\n");
    for (const args of [
      ["init", "-q", "-b", "main"],
      ["remote", "add", "origin", `https://github.com/acme/${name}`],
      ["add", "."],
      ["-c", "user.name=judge", "-c", "user.email=judge@example.com", "commit", "-qm", "start"],
    ]) {
      const { code, stderr } = await run("git", args, env, folder);
      if (code !== 0) throw new Error(`git ${args.join(" ")}: ${stderr}`);
    }
    writeFileSync(join(folder, "src/total.rs"), "fn total() -> f64 { 0.1 }\n");
    return folder;
  }

  /** Records a lint in `folder`, judged as `verdicts` say, and gives its id. */
  async function lint(folder: string, verdicts: object, args: string[], more: Environment = {}): Promise<string> {
    const said = at("verdicts.json");
    writeFileSync(said, JSON.stringify(verdicts));
    const recording = { ...env, LLMLINT_HISTORY_DIR: history, LLMLINT_MOCK_VERDICTS: said, ...more };
    const { stdout, stderr } = await run(LLMLINT, ["--diff", "--format", "json", ...args], recording, folder);
    const id: unknown = JSON.parse(stdout || "{}").history_id;
    if (typeof id !== "string") throw new Error(`the lint in ${folder} was not recorded: ${stderr}`);
    return id;
  }

  const shop = await repository("shop", `version: 1\nfiles:\n  include: ["src/**"]\n${RULES}`);
  const notes = await repository("notes", `version: 1\nhistory:\n  dir: ${JSON.stringify(at("elsewhere"))}\n${NOTES}`);
  const failing = { money_is_exact: { holds: false, rationale: "It adds up a FLOAT." }, names_are_words: true };
  const passing = { money_is_exact: true, names_are_words: true };
  const kept = { LLMLINT_MOCK_HISTORY: sessions };
  const failed = await lint(shop, failing, ["--label", "turn=1"], kept);
  const lost = await lint(shop, passing, ["--label", "turn=2"], kept);
  const unkept = await lint(notes, { links_resolve: true }, []);
  const elsewhere = await lint(shop, passing, [], { LLMLINT_HISTORY_DIR: at("elsewhere") });
  const answer = await commandLine(LLMLINT, COMMANDS, env).ask({
    function: "history_run",
    operands: [lost],
    options: { dir: history },
  });
  if ("refused" in answer) throw new Error(`the lint ${lost} was not given: ${answer.refused}`);
  // The conformance suite holds this command's document to this type.
  const [judged] = (answer.document as HistoryRun).conversations;
  if (!judged) throw new Error(`the lint ${lost} kept no conversation`);
  // As a person deleting the harness's own record of it does.
  const files = readdirSync(sessions, { recursive: true, encoding: "utf8" });
  rmSync(join(sessions, files.find((file) => file.endsWith(`${judged.session}.jsonl`)) ?? ""));

  let copies = 0;
  return {
    at,
    env,
    history,
    shop,
    notes,
    runs: { failed, lost, unkept, elsewhere },
    /** The history as it was before any plugin was asked, for one asker to change. */
    copy() {
      copies += 1;
      const folder = at("copies", String(copies));
      cpSync(at("pristine"), folder, { recursive: true });
      return folder;
    },
    seal: () => cpSync(history, at("pristine"), { recursive: true }),
    /** Writes the user-level config, or takes it away. */
    configure(settings?: object) {
      const file = at("home", ".llmlint.yml");
      if (settings) writeFileSync(file, JSON.stringify({ history: settings }));
      else rmSync(file, { force: true });
    },
    remove: () => rmSync(root, { recursive: true, force: true }),
  };
}
export type Machine = Awaited<ReturnType<typeof machine>>;

export const committedBundle = (): object => JSON.parse(readFileSync(BUNDLE, "utf8"));
