import { afterAll, beforeAll, describe, expect, setDefaultTimeout, test } from "bun:test";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { HistoryRuleOptions, HistoryRulesOptions, HistoryRunsOptions } from "@llmlint/sdk";
import type {
  HistoryConversation,
  HistoryDiff,
  HistoryList,
  HistoryOverview,
  HistoryPrune,
  HistoryRefresh,
  HistoryRule,
  HistoryRules,
  HistoryRun,
  HistoryUsage,
  RuleSet,
} from "@llmlint/sdk/types";
import { type Answer, type Asked, type Asker, run, unasked } from "@llmlint/typescript-tools";
import { type Case, cases } from "./cases.ts";
import {
  askers,
  COMMANDS,
  committedBundle,
  JUDGED,
  LLMLINT,
  type Machine,
  machine,
  type Name,
  plugin,
  ROOT,
  SHARED_RULE,
  SINCE,
} from "./machine.ts";

// Each answer is a program's, over a history on disk.
setDefaultTimeout(120_000);

let here: Machine;
let all: ReturnType<typeof askers>;
let asked: Case[];

/** The document behind each function. */
interface Answers {
  rule_set: RuleSet;
  history_overview: HistoryOverview;
  history_runs: HistoryList;
  history_run: HistoryRun;
  history_diff: HistoryDiff;
  history_conversation: HistoryConversation;
  history_rules: HistoryRules;
  history_rule: HistoryRule;
  history_refresh: HistoryRefresh;
  history_usage: HistoryUsage;
  history_prune: HistoryPrune;
}

type About<Of extends Name> = Asked & { readonly function: Of };

const ask = <Of extends Name>(of: Of, options: Asked["options"], ...operands: Asked["operands"]): About<Of> => ({
  function: of,
  operands,
  options,
});

/** What `asker` answers, which must be a document. */
async function document<Of extends Name>(asker: Asker, question: About<Of>): Promise<Answers[Of]> {
  const answer = await asker.ask(question);
  if ("refused" in answer) throw new Error(`${asker.language} refused ${JSON.stringify(question)}: ${answer.refused}`);
  return answer.document as Answers[Of]; // What holds it to that type is what this suite tests.
}

beforeAll(async () => {
  here = await machine();
  writeFileSync(here.at("strict.yml"), "version: 1\nrules:\n  - { name: strict, description: It is strict. }\n");
  here.seal();
  all = askers(here.env);
  const dated = { dir: here.history, discovery: [plugin()], since: SINCE };
  await document(all.cli, ask("history_refresh", { dir: here.history, discovery: [plugin()] }));
  const next = async (name: "history_runs" | "history_rules" | "history_rule", ...operands: string[]) => {
    const { next_cursor } = await document(all.cli, ask(name, { ...dated, limit: 1 }, ...operands));
    if (next_cursor === null) throw new Error(`${name} has no second page`);
    return next_cursor;
  };
  const failed = await document(all.cli, ask("history_run", { dir: here.history }, here.runs.failed));
  asked = cases(here, {
    session: failed.conversations[0]?.session ?? "",
    history_runs: await next("history_runs"),
    history_rules: await next("history_rules"),
    history_rule: await next("history_rule", "money_is_exact"),
  });
});
afterAll(() => {
  all?.stop();
  here?.remove();
});

/** `answer` without what is each asker's own: its copy of the history, and when it asked. */
function shared(answer: Answer, folder?: string): Answer {
  const text = JSON.stringify(answer).replace(/"last_reached":"[^"]+"/g, '"last_reached":"then"');
  return JSON.parse(folder ? text.replaceAll(JSON.stringify(folder).slice(1, -1), "its copy") : text);
}

/** Asks a case, of the history or of a copy of it. */
async function answered(asker: Asker, each: Case, options = each.options): Promise<Answer> {
  const folder = each.changes ? here.copy() : undefined;
  const answer = await asker.ask({ ...each, options: folder ? { ...options, dir: folder } : options });
  return shared(answer, folder);
}

/** `does` for each of `items`, a few at a time. */
async function each<T>(items: readonly T[], does: (item: T) => Promise<void>): Promise<void> {
  const left = [...items];
  await Promise.all(
    Array.from({ length: 6 }, async () => {
      for (let item = left.shift(); item !== undefined; item = left.shift()) await does(item);
    }),
  );
}

/** Every order @llmlint/sdk's types name, all of them and no other, or this does not compile. */
const SORTS = {
  history_runs: { newest: true, oldest: true, failed: true } satisfies Orders<HistoryRunsOptions>,
  history_rules: { newest: true, name: true, failed: true, evaluated: true } satisfies Orders<HistoryRulesOptions>,
  history_rule: { newest: true, oldest: true } satisfies Orders<HistoryRuleOptions>,
};
type Orders<Options extends { sort?: string | undefined }> = Record<NonNullable<Options["sort"]>, true>;

/** Prints the orders llmlint-sdk's types name for the options class it is given. */
const PYTHON_SORTS = `import json, sys, typing
from llmlint_sdk import options
kinds = typing.get_args(typing.get_type_hints(getattr(options, sys.argv[1]))["sort"])
print(json.dumps([order for kind in kinds for order in typing.get_args(kind)]))`;

describe("every question and option", () => {
  test.each([
    ["history_runs", "HistoryRunsOptions"],
    ["history_rules", "HistoryRulesOptions"],
    ["history_rule", "HistoryRuleOptions"],
  ] as const)("the orders of %s are the command's own in each language's types", async (name, options) => {
    const help = await run(LLMLINT, [...COMMANDS[name], "-h"]);
    const orders = help.stdout.match(/--sort .*\[possible values: ([^\]]+)\]/)?.[1]?.split(", ");
    expect(Object.keys(SORTS[name])).toEqual(orders ?? []);
    const uv = join(ROOT, "tools/python/uv.mjs");
    const python = await run(process.execPath, [uv, "run", "python", "-c", PYTHON_SORTS, options]);
    expect(python.stderr).toBe("");
    expect(JSON.parse(python.stdout)).toEqual(orders);
  });

  test("gives in each language the document the command prints, and an option that is dropped is seen", async () => {
    const wrong: string[] = [];
    await each(asked, async (one) => {
      const question = `${one.function}(${JSON.stringify([...one.operands, one.options])})`;
      const [printed, unlike, ...given] = await Promise.all([
        answered(all.cli, one),
        one.unlike && answered(all.cli, one, one.unlike),
        ...all.sdks.map((sdk) => answered(sdk, one)),
      ]);
      if (Bun.deepEquals(printed, unlike)) wrong.push(`${question} is answered the same without its option`);
      for (const [index, answer] of given.entries()) {
        if (agree(printed, answer, all.sdks[index]?.language)) continue;
        wrong.push(
          `${all.sdks[index]?.language}: ${question}\n  ${JSON.stringify(answer)}\n  not ${JSON.stringify(printed)}`,
        );
      }
    });
    expect(wrong).toEqual([]);
  });

  test("covers every history question, filter and setting the command line has", async () => {
    // `rules` has another use, whose options `--all` does without.
    const apart = { rule_set: ["--files", "--diff", "--exclude", "--format"] };
    const formats = Object.fromEntries(Object.keys(COMMANDS).map((name) => [name, ["--format"]]));
    expect(await unasked(LLMLINT, COMMANDS, ["history"], asked, { ...formats, ...apart })).toEqual([]);
    const fewer = asked.filter(({ options }) => !("search" in options || "discovery" in options));
    const missing = await unasked(LLMLINT, COMMANDS, ["history"], fewer, { ...formats, ...apart });
    expect(missing).toContain("history runs --search");
    expect(missing).toContain("history usage --discovery");
    const { history_usage: _, ...commands } = COMMANDS;
    expect(await unasked(LLMLINT, commands, ["history"], asked, { ...formats, ...apart })).toEqual(["history usage"]);
  });
});

/** Whether an SDK said what the command did. The library's own words are the command's without its name. */
function agree(printed: Answer, given: Answer, language?: string): boolean {
  if (language === "Rust" && "refused" in printed && "refused" in given) {
    return printed.refused.includes(given.refused) && printed.exit_code === given.exit_code;
  }
  return Bun.deepEquals(printed, given, true);
}

test("a refusal carries the command's own words and exit code", async () => {
  const own = { dir: here.history, discovery: [] };
  const refused: [About<Name>, string][] = [
    [ask("history_run", own, "none"), 'no run with id "none"'],
    [ask("history_conversation", own, here.runs.failed, 9), "numbered 0 to 0"],
    [ask("history_runs", { ...own, discovered_by: "elsewhere" }), "is registered as"],
    [ask("history_rule", own, "no_such_rule"), "no recorded rule is named"],
    [ask("history_runs", { ...own, cursor: "made-up" }), "made-up"],
    // What the command line itself refuses, before there is a question.
    [ask("history_runs", { ...own, limit: 0 }), "--limit"],
    [ask("history_runs", { ...own, since: "--until" }), "is no date"],
    [ask("history_prune", own), "--before"],
    [ask("rule_set", { cwd: here.shop, config: [here.at("absent.yml")] }), "absent.yml"],
  ];
  for (const [question, words] of refused) {
    const flags = Object.entries(question.options).some(([name, value]) => name === "since" || value === 0);
    const byLibrary = !flags && question.function !== "history_prune";
    // A value that reads as a flag has no spelling with its flag apart.
    const args = [...COMMANDS[question.function], "--since=--until", "--dir", here.history, "--no-discovery"];
    const said = question.options.since ? await run(LLMLINT, args, here.env) : undefined;
    const printed = said ? { refused: said.stderr.trim(), exit_code: said.code } : await all.cli.ask(question);
    expect(printed).toEqual({ refused: expect.stringContaining(words), exit_code: 2 });
    for (const sdk of all.sdks.filter(({ language }) => byLibrary || language !== "Rust")) {
      const given = await sdk.ask(question);
      expect({ question, language: sdk.language, same: agree(printed, given, sdk.language), given }).toMatchObject({
        same: true,
      });
    }
  }
});

test("a failing rule leads to its run, its verdict and the whole transcript behind it", async () => {
  const own = { dir: here.history, discovery: [] };
  for (const sdk of all.sdks) {
    const rules = await document(sdk, ask("history_rules", { ...own, outcome: "fail" }));
    expect(rules.rows.map((row) => row.definition.name)).toEqual(["money_is_exact"]);
    const rule = await document(
      sdk,
      ask("history_rule", { ...own, outcome: "fail" }, rules.rows[0]?.definition.id ?? ""),
    );
    expect(rule.evaluations.map((each) => each.run)).toEqual([here.runs.failed]);
    const judged = await document(sdk, ask("history_run", own, rule.evaluations[0]?.run ?? ""));
    const verdict = judged.outcomes.find((each) => each.rule_id === rule.definition.id);
    expect(verdict).toMatchObject({ outcome: "fail", rationale: "It adds up a FLOAT.", conversations: [0] });

    const question = ask("history_conversation", own, judged.id, verdict?.conversations[0] ?? -1);
    const conversation = await document(sdk, question);
    expect(conversation).toEqual(await document(all.cli, question));
    expect(conversation.unavailable).toBeNull();
    expect(conversation.records).toEqual([
      expect.objectContaining({
        text: expect.stringContaining("It adds up a FLOAT."),
        events: [expect.objectContaining({ kind: "tool_call" }), expect.objectContaining({ kind: "tool_result" })],
      }),
    ]);

    for (const [id, reason] of [
      [here.runs.unkept, "not-recorded"],
      [here.runs.lost, "missing"],
    ] as const) {
      const none = await document(sdk, ask("history_conversation", own, id, 0));
      expect({ sdk: sdk.language, ...none }).toMatchObject({ records: null, unavailable: reason });
    }
  }
});

test("the schemas and the types both SDKs are made from are the built program's own", async () => {
  const { stdout } = await run(LLMLINT, ["schema"], here.env);
  expect(JSON.parse(stdout)).toEqual(committedBundle());
  const checks = [
    ["sdks/typescript/scripts/generate.ts", "--check"],
    ["tools/python/uv.mjs", "run", "python", "sdks/python/generate.py", "--check"],
  ];
  const checked = await Promise.all(checks.map((args) => run(process.execPath, args, process.env, ROOT)));
  expect(checked).toEqual(checks.map(() => ({ code: 0, stdout: "", stderr: "" })));
});

describe("with a discovery plugin beside this machine's history", () => {
  /** What `asker` answers each question that lists or counts, and where the plugin stands in them all. */
  async function listed(asker: Asker, options: Asked["options"]) {
    const answers = await Promise.all([
      document(asker, ask("history_overview", options)),
      document(asker, ask("history_runs", options)),
      document(asker, ask("history_rules", options)),
      document(asker, ask("history_rule", options, SHARED_RULE)),
    ]);
    const standings = answers.map(({ discovery }) => discovery.find((one) => one.name === "other-machine"));
    expect(standings).toEqual(standings.map(() => standings[0]));
    const told = answers.map(({ discovery: _, ...rest }) => rest);
    const [standing] = standings;
    if (!standing) throw new Error(`${asker.language} says nothing of the plugin`);
    return { told, runs: answers[1], standing };
  }

  test("a refresh by its own function and by a question's is followed by the same runs and rules, whose plugin may then be lost", async () => {
    const reached: object[][] = [];
    for (const sdk of all.sdks) {
      for (const way of ["its own function", "a question"]) {
        const own = { dir: here.copy(), discovery: [plugin()], since: SINCE };
        const { dir, discovery } = own;
        const before = await document(sdk, ask("history_runs", own));
        expect(before.discovery[1]).toMatchObject({ state: "unavailable", reason: "not-yet-reached" });
        expect(before.total).toBe(3);
        if (way === "a question") await document(sdk, ask("history_overview", { ...own, refresh: true }));
        else await document(sdk, ask("history_refresh", { dir, discovery }));

        const after = await listed(sdk, own);
        expect(after.standing).toMatchObject({ state: "ok", reason: null });
        expect(new Set(after.runs.rows.map((row) => row.discovered_by))).toEqual(new Set(["local", "other-machine"]));
        const theirs = await listed(sdk, { ...own, discovered_by: "other-machine" });
        expect(theirs.runs.total).toBe(3);
        reached.push(after.told, theirs.told);

        const lost = { ...own, discovery: [plugin("--as", "unreachable")] };
        const refresh = await document(sdk, ask("history_refresh", { dir, discovery: lost.discovery }));
        const still = await listed(sdk, lost);
        expect(still.told).toEqual(after.told);
        expect(still.standing).toMatchObject({ state: "unavailable", last_reached: after.standing.last_reached });
        expect(still.standing.reason).not.toBe("not-yet-reached");
        expect(refresh.discovery.slice(1)).toEqual([still.standing]);
      }
    }
    expect(reached).toEqual(reached.map((_, index) => reached[index % 2] ?? []));
    const printed = await listed(all.cli, { dir: here.history, discovery: [plugin()], since: SINCE });
    expect(reached[0]).toEqual(printed.told);
  });

  // Windows has no named pipe in a folder, which is what shows here that nobody opened a file.
  test.skipIf(process.platform === "win32")("a record naming a local file opens nothing", async () => {
    const path = here.at("nobody-writes-to-this");
    expect((await run("mkfifo", [path])).code).toBe(0);
    // Whoever opens it to read waits for ever, and whoever starts a harness is seen to.
    const spawned = here.at("spawned");
    const watching = askers({ ...here.env, LLMLINT_MOCK_SPAWNLOG: spawned });
    try {
      for (const sdk of watching.sdks) {
        const own = { dir: here.copy(), discovery: [plugin("--path", path)] };
        const { discovery } = await document(sdk, ask("history_refresh", own));
        expect(discovery[1]).toMatchObject({ state: "ok" });
        await listed(sdk, { ...own, since: SINCE });
        expect(await document(sdk, ask("history_run", own, JUDGED))).toMatchObject({ directory: path });
        await document(sdk, ask("history_diff", own, JUDGED));
        const { conversation, records } = await document(sdk, ask("history_conversation", own, JUDGED, 0));
        expect(conversation).toMatchObject({ project: path, state: "recorded" });
        expect(records).toHaveLength(1);
        expect(existsSync(spawned)).toBe(false);
      }
      // The log is where it would have been seen: a run of this machine's own is read by its harness.
      for (const sdk of watching.sdks.slice(0, 1)) {
        await document(sdk, ask("history_conversation", { dir: here.history }, here.runs.failed, 0));
      }
      expect(existsSync(spawned)).toBe(true);
    } finally {
      watching.stop();
    }
  });
});

test("the history directory and the plugins are the same by argument, environment and user-level config, the argument first", async () => {
  // The user-level config is read where no folder above has one of its own.
  const cwd = here.at("home");
  const none = { dir: here.at("nothing-here"), discovery: [] };
  const given = { dir: here.history, discovery: [plugin()] };
  const wanted = await document(all.cli, ask("history_runs", { ...given, since: SINCE }));
  expect(wanted.total).toBe(6);
  const empty = await document(all.cli, ask("history_runs", { ...none, since: SINCE }));
  expect(empty.total).toBe(0);
  const variables = ({ dir, discovery }: typeof none | typeof given) => ({
    ...here.env,
    LLMLINT_HISTORY_DIR: dir,
    LLMLINT_HISTORY_DISCOVERY: JSON.stringify(discovery),
  });
  const layers = [
    { name: "environment", env: variables(given), config: none, options: {} },
    { name: "user-level config", env: here.env, config: given, options: {} },
    { name: "argument over both", env: variables(none), config: none, options: given },
    { name: "empty argument over both", env: variables(given), config: given, options: none, answer: empty },
  ];
  for (const { name, env, config, options, answer = wanted } of layers) {
    here.configure(config);
    const layered = askers(env);
    try {
      for (const asker of [layered.cli, ...layered.sdks]) {
        const said = await document(asker, ask("history_runs", { ...options, cwd, since: SINCE }));
        expect({ name, language: asker.language, said }).toEqual({ name, language: asker.language, said: answer });
      }
    } finally {
      layered.stop();
      here.configure();
    }
  }
});

test("a plugin's entry has every member the config's schema gives one", () => {
  const { $defs } = JSON.parse(readFileSync(new URL("../../assets/llmlint.schema.json", import.meta.url), "utf8"));
  expect(Object.keys(plugin()).sort()).toEqual(Object.keys($defs.DiscoveryPlugin.properties).sort());
});
