import { afterAll, beforeAll, describe, expect, setDefaultTimeout, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { HistoryRule } from "@llmlint/sdk/types";
import type {
  RuleExamples,
  TestCase,
  TestCaseOptions,
  TestCases,
  TestCasesOptions,
  TestEvaluations,
  TestEvaluationsOptions,
  TestLint,
  TestPrune,
  TestRefresh,
  TestSuite,
  TestSuites,
  TestSuitesOptions,
  TestUsage,
} from "@llmlint/test-sdk/types";
import { type Answer, type Asked, type Asker, agree, disagreements, run, unasked } from "@llmlint/typescript-tools";
import { type Case, cases } from "./cases.ts";
import {
  askers,
  COMMANDS,
  type Environment,
  LLMLINT,
  LLMLINT_TEST,
  llmlintAskers,
  type Machine,
  machine,
  type Name,
  plugin,
  ROOT,
  RULE,
  SINCE,
  spelled,
  THEIR_RULE,
} from "./machine.ts";

// Each answer is a program's, over a history on disk.
setDefaultTimeout(120_000);

/** The document behind each function. */
interface Answers {
  rule_examples: RuleExamples;
  test_suites: TestSuites;
  test_suite: TestSuite;
  test_cases: TestCases;
  test_case: TestCase;
  test_evaluations: TestEvaluations;
  test_run: TestLint;
  test_diff: TestLint;
  test_conversation: TestLint;
  test_refresh: TestRefresh;
  test_usage: TestUsage;
  test_prune: TestPrune;
  /** llmlint's own. */
  history_rule: HistoryRule;
}

type About<Of extends keyof Answers> = Asked & { readonly function: Of };

const ask = <Of extends keyof Answers>(
  of: Of,
  options: Asked["options"],
  ...operands: Asked["operands"]
): About<Of> => ({ function: of, operands, options });

/** What `asker` answers, which must be a document. */
async function document<Of extends keyof Answers>(asker: Asker, question: About<Of>): Promise<Answers[Of]> {
  const answer = await asker.ask(question);
  if ("refused" in answer) throw new Error(`${asker.language} refused ${JSON.stringify(question)}: ${answer.refused}`);
  return answer.document as Answers[Of]; // What holds it to that type is what this suite tests.
}

let here: Machine;
let all: ReturnType<typeof askers>;
let asked: Case[];
/** The documents the SDKs are made from. */
const made = JSON.parse(readFileSync(join(ROOT, "llmlint-test/sdks/documents.json"), "utf8"));
/** Whether the built llmlint describes a shape in other words than the release the SDKs are made from. */
let ahead: boolean;

beforeAll(async () => {
  here = await machine();
  all = askers(here.env);
  const theirs = JSON.parse((await run(LLMLINT, ["schema"], here.env)).stdout).$defs;
  ahead = Object.entries(theirs).some(
    ([name, shape]) => name in made.$defs && !Bun.deepEquals(shape, made.$defs[name]),
  );
  const dated = { dir: here.history, discovery: [plugin()], since: SINCE };
  await document(all.cli, ask("test_refresh", { dir: here.history, discovery: [plugin()] }));
  const next = async (
    name: "test_suites" | "test_cases" | "test_case" | "test_evaluations",
    options: object,
    ...operands: string[]
  ) => {
    const { next_cursor } = await document(all.cli, ask(name, { ...dated, limit: 1, ...options }, ...operands));
    if (next_cursor === null) throw new Error(`${name} has no second page`);
    return next_cursor;
  };
  asked = cases(here, {
    test_suites: await next("test_suites", {}),
    test_cases: await next("test_cases", {}),
    test_case: await next("test_case", {}, "cents"),
    test_evaluations: await next("test_evaluations", { rule: "money_is_exact" }),
  });
});
afterAll(() => {
  all?.stop();
  here?.remove();
});

type Members = Record<string, unknown>;
const isObject = (value: unknown): value is Members =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** `whole` without the members `part` lacks. */
function within(whole: unknown, part: unknown): unknown {
  if (Array.isArray(whole) && Array.isArray(part)) return whole.map((each, at) => within(each, part[at]));
  if (!isObject(whole) || !isObject(part)) return whole;
  const held = Object.entries(whole).filter(([name]) => name in part);
  return Object.fromEntries(held.map(([name, each]) => [name, within(each, part[name])]));
}

/** `printed`, where an llmlint document inside may have members of a later llmlint's that `given` lacks. */
function readable(printed: Answer, given: Answer): Answer {
  if (!("document" in printed && "document" in given)) return printed;
  const [whole, part] = [printed.document, given.document];
  if (!isObject(whole) || !isObject(part)) return printed;
  const inner = ["run", "diff", "conversation"].filter((name) => isObject(whole[name]));
  return {
    document: { ...whole, ...Object.fromEntries(inner.map((name) => [name, within(whole[name], part[name])])) },
  };
}

/** Whether an SDK gave what the command printed: all of it, but for what a later llmlint's documents gained. */
const agrees = (printed: Answer, given: Answer, language: string) =>
  agree(ahead ? readable(printed, given) : printed, given, language);

/** The values @llmlint/test-sdk's types name for an option, all of them and no other, or this does not compile. */
const CHOICES = {
  test_suites: {
    options: "TestSuitesOptions",
    sort: { newest: true, oldest: true, unexpected: true } satisfies Named<TestSuitesOptions["sort"]>,
    as_expected: { yes: true, no: true } satisfies Named<TestSuitesOptions["as_expected"]>,
  },
  test_cases: {
    options: "TestCasesOptions",
    sort: { unexpected: true, newest: true, oldest: true, name: true } satisfies Named<TestCasesOptions["sort"]>,
    as_expected: { yes: true, no: true } satisfies Named<TestCasesOptions["as_expected"]>,
  },
  test_case: {
    options: "TestCaseOptions",
    sort: { newest: true, oldest: true } satisfies Named<TestCaseOptions["sort"]>,
    as_expected: { yes: true, no: true } satisfies Named<TestCaseOptions["as_expected"]>,
  },
  test_evaluations: {
    options: "TestEvaluationsOptions",
    sort: { newest: true, oldest: true } satisfies Named<TestEvaluationsOptions["sort"]>,
    as_expected: { yes: true, no: true } satisfies Named<TestEvaluationsOptions["as_expected"]>,
  },
};
type Named<Choice extends string | undefined> = Record<NonNullable<Choice>, true>;

/** Prints the values llmlint-test-sdk's types name for `sort` and `as_expected` in the options class it is given. */
const PYTHON_CHOICES = `import json, sys, typing
from llmlint_test_sdk import options
hints = typing.get_type_hints(getattr(options, sys.argv[1]))
named = lambda name: [each for kind in typing.get_args(hints[name]) for each in typing.get_args(kind)]
print(json.dumps([named("sort"), named("as_expected")]))`;

const PYTHON = [join(ROOT, "tools/python/uv.mjs"), "run", "python"];

describe("every question and option", () => {
  test.each(["test_suites", "test_cases", "test_case", "test_evaluations"] as const)(
    "the values an option of %s can have are the command's own in each language's types",
    async (name) => {
      const help = await run(LLMLINT_TEST, [...COMMANDS[name], "-h"]);
      const values = (flag: string) =>
        help.stdout.match(new RegExp(`${flag} .*\\[possible values: ([^\\]]+)\\]`))?.[1]?.split(", ") ?? [];
      const listed = [values("--sort"), values("--as-expected")];
      const { options, sort, as_expected } = CHOICES[name];
      expect([Object.keys(sort), Object.keys(as_expected)]).toEqual(listed);
      const python = await run(process.execPath, [...PYTHON, "-c", PYTHON_CHOICES, options]);
      expect(python.stderr).toBe("");
      expect(JSON.parse(python.stdout)).toEqual(listed);
    },
  );

  test("gives in each language the document the command prints, and an option that is dropped is seen", async () => {
    expect(await disagreements(asked, all.cli, all.sdks, () => here.copy(), agrees)).toEqual([]);
  });

  test("covers every history question, filter and setting the command line has, and `examples`", async () => {
    const formats = Object.fromEntries(Object.keys(COMMANDS).map((name) => [name, ["--format"]]));
    const typed = asked.map(spelled);
    expect(await unasked(LLMLINT_TEST, COMMANDS, ["history"], typed, formats)).toEqual([]);
    const fewer = typed.filter(({ options }) => !("search" in options || "set" in options));
    const missing = await unasked(LLMLINT_TEST, COMMANDS, ["history"], fewer, formats);
    expect(missing).toContain("history suites --search");
    expect(missing).toContain("history usage --set");
    expect(missing).toContain("examples --set");
    const { test_usage: _, ...commands } = COMMANDS;
    expect(await unasked(LLMLINT_TEST, commands, ["history"], typed, formats)).toEqual(["history usage"]);
  });
});

test("only a member a later llmlint's own document gained may be missing from an answer", () => {
  const given = { document: { suite: "a", run: { id: "b", outcomes: [{ rule_id: "c" }] } } };
  const later = { document: { suite: "a", run: { id: "b", outcomes: [{ rule_id: "c", later: 1 }], later: 2 } } };
  expect(readable(later, given)).toEqual(given);
  const own = { document: { ...given.document, later: 1 } };
  expect(readable(own, given)).toEqual(own);
  const other = { document: { suite: "a", run: { id: "z", outcomes: [] } } };
  expect(readable(other, given)).toEqual(other);
});

test("a refusal carries the command's own words and exit code", async () => {
  const own = { dir: here.history, discovery: [] };
  const gone = { cwd: here.shop, config: join(here.shop, "gone/llmlint-test.yaml") };
  const { wrong } = here.suites;
  const refused: { question: About<Name>; words: string; code?: number; typed?: true }[] = [
    { question: ask("test_suite", own, "none"), words: "none" },
    { question: ask("test_case", own, "no-such-case"), words: "no-such-case" },
    { question: ask("test_conversation", own, wrong, "cents", 9), words: "numbered from 0 to 0" },
    { question: ask("test_suites", { ...own, discovered_by: "elsewhere" }), words: "is registered as" },
    { question: ask("test_evaluations", { ...own, rule: "no_such_rule" }), words: "no_such_rule" },
    { question: ask("test_run", { ...own, session: "none" }), words: "none" },
    { question: ask("test_suites", { ...own, set: "history.nope=1" }), words: "no such setting" },
    { question: ask("rule_examples", { cwd: here.shop, cases: "nope" }), words: "nope" },
    // A case with no example to give, beside one that has one.
    { question: ask("rule_examples", gone), words: 'left out case "gone"', code: 1 },
    // What the command line itself refuses, before there is a question.
    { question: ask("test_suites", { ...own, limit: 0 }), words: "--limit", typed: true },
    { question: ask("test_suites", { ...own, since: "yesterday" }), words: "is no date", typed: true },
    { question: ask("test_evaluations", own), words: "--rule", typed: true },
    { question: ask("test_prune", own), words: "--before", typed: true },
    { question: ask("test_prune", { ...own, keep: 1, before: SINCE }), words: "--keep", typed: true },
  ];
  for (const { question, words, code = 2, typed = false } of refused) {
    const printed = await all.cli.ask(question);
    expect(printed).toEqual({ refused: expect.stringContaining(words), exit_code: code });
    for (const sdk of all.sdks.filter(({ language }) => !typed || language !== "Rust")) {
      const given = await sdk.ask(question);
      const same = !("refused" in printed && "refused" in given)
        ? false
        : agree(typed ? spokenAlike(printed) : printed, typed ? spokenAlike(given) : given, sdk.language);
      expect({ question, language: sdk.language, given, same }).toMatchObject({ same: true });
    }
  }
});

/** A refusal without the usage line, which repeats the flags as they were typed and in their order. */
const spokenAlike = (answer: Answer): Answer =>
  "refused" in answer ? { ...answer, refused: answer.refused.replace(/^Usage: .*$/m, "") } : answer;

describe("from one rule's id", () => {
  const theirs = () => ({ dir: here.at("lints"), discovery: [] });

  test("its history is llmlint's to give, its tests this package's, and a wrong case leads to the records behind it", async () => {
    const own = { dir: here.history, discovery: [] };
    const llmlint = llmlintAskers(here.env);
    try {
      for (const [at, sdk] of all.sdks.entries()) {
        const real = llmlint.sdks[at];
        if (real?.language !== sdk.language) throw new Error(`llmlint has no SDK for ${sdk.language}`);
        const history = await document(real, ask("history_rule", theirs(), RULE));
        expect(history.definition).toMatchObject({ id: RULE, name: "money_is_exact" });
        expect(history.evaluations).toHaveLength(1);

        const tested = await document(sdk, ask("test_evaluations", { ...own, rule: RULE }));
        expect(tested.rule.id).toBe(history.definition.id);
        expect(tested.evaluations.map(({ suite, outcome }) => [suite, outcome])).toEqual([
          [here.suites.right, "fail"],
          [here.suites.wrong, "fail"],
          [here.suites.before, "pass"],
        ]);
        const { rows } = await document(sdk, ask("test_cases", { ...own, rule: RULE }));
        expect(rows.map(({ name, passed }) => [name, passed])).toEqual([
          ["cents", false],
          ["float-price", true],
        ]);
        const { examples } = await document(
          sdk,
          ask("rule_examples", { cwd: here.shop, rule: history.definition.name }),
        );
        expect(examples.map((each) => [each.rule_id, each.verdict, each.case])).toEqual([
          [RULE, "pass", "cents"],
          [RULE, "fail", "float-price"],
        ]);

        const wrong = await document(sdk, ask("test_case", { ...own, as_expected: "no" }, "cents"));
        const [ran] = wrong.runs;
        expect(ran?.suite).toBe(here.suites.wrong);
        const question = ask("test_conversation", own, ran?.suite ?? "", "cents", ran?.conversations[0]?.index ?? -1);
        const given = await document(sdk, question);
        expect(given).toEqual(await document(all.cli, question));
        expect(given.conversation?.unavailable).toBeNull();
        expect(given.conversation?.records).toEqual([
          expect.objectContaining({
            text: expect.stringContaining("It adds up a FLOAT."),
            events: [expect.objectContaining({ kind: "tool_call" }), expect.objectContaining({ kind: "tool_result" })],
          }),
        ]);
      }
    } finally {
      llmlint.stop();
    }
  });

  test("a conversation that was not recorded, or was deleted, gives its reason", async () => {
    const own = { dir: here.history, discovery: [] };
    for (const sdk of all.sdks) {
      for (const [suite, name, reason] of [
        [here.suites.unkept, "link", "not-recorded"],
        [here.suites.right, "float-price", "missing"],
      ] as const) {
        const { conversation } = await document(sdk, ask("test_conversation", own, suite, name, 0));
        expect({ sdk: sdk.language, ...conversation }).toMatchObject({ records: null, unavailable: reason });
      }
    }
  });

  test("each README's few lines say what the two know of it", async () => {
    const env: Environment = {
      ...here.env,
      LLMLINT_BIN: LLMLINT,
      LLMLINT_TEST_BIN: LLMLINT_TEST,
      LLMLINT_TEST_HISTORY__DIR: here.history,
    };
    const joined = (path: string, language: string) => {
      const text = readFileSync(join(ROOT, path), "utf8").split("## A rule's tests beside its history")[1];
      const code = text?.match(new RegExp(`\`\`\`${language}\\r?\\n([^]*?)\`\`\``))?.[1];
      if (!code) throw new Error(`${path} joins the two in no ${language}`);
      return code;
    };
    const said = [
      "money_is_exact: judged 1 times in real work, 3 in tests",
      "not as expected: cents",
      "as expected: float-price",
      "pass: Count the total in cents",
      "fail: Add up prices",
    ];
    // Both read the suite of the directory they are in, which has neither SDK installed.
    const typescript = joined("llmlint-test/sdks/typescript/README.md", "ts").replace(
      /from "(@llmlint\/[^"]+)"/g,
      (_, name) => `from ${JSON.stringify(Bun.resolveSync(name, import.meta.dir))}`,
    );
    const python = [...PYTHON, "-c", joined("llmlint-test/sdks/python/README.md", "python")];
    for (const args of [["-e", typescript], python]) {
      const { code, stdout, stderr } = await run(process.execPath, args, env, here.shop);
      expect({ code, stderr, said: stdout.trim().split(/\r?\n/) }).toEqual({ code: 0, stderr: "", said });
    }
  });
});

test("the schemas and the types both SDKs are made from are the built program's own", async () => {
  const { stdout } = await run(LLMLINT_TEST, ["schema"], here.env);
  const printed = JSON.parse(stdout);
  expect(made.properties).toEqual(printed.properties);
  for (const [name, shape] of Object.entries<Members>(printed.$defs)) {
    const theirs = shape["x-llmlint-schema"];
    // One of llmlint's own is described there, where the command only names it.
    if (typeof theirs === "string") expect(made.$defs[name].$ref.replace("#/$defs/", "")).toBe(typeOf(theirs));
    else expect({ name, shape: made.$defs[name] }).toEqual({ name, shape });
  }
  const checks = [
    ["llmlint-test/sdks/typescript/scripts/generate.ts", "--check"],
    [...PYTHON, "llmlint-test/sdks/python/generate.py", "--check"],
  ];
  const checked = await Promise.all(checks.map((args) => run(process.execPath, args, process.env, ROOT)));
  expect(checked).toEqual(checks.map(() => ({ code: 0, stdout: "", stderr: "" })));
});

/** `history-run`'s type, `HistoryRun`. */
const typeOf = (document: string) => document.replace(/(?:^|-)([a-z])/g, (_, letter: string) => letter.toUpperCase());

describe("with a discovery plugin beside this machine's suite runs", () => {
  /** What `asker` answers each question that lists, and where the plugin stands in them all. */
  async function listed(asker: Asker, options: Asked["options"]) {
    const suites = await document(asker, ask("test_suites", options));
    const answers = [
      suites,
      await document(asker, ask("test_cases", options)),
      await document(asker, ask("test_case", options, "split")),
      await document(asker, ask("test_evaluations", { ...options, rule: THEIR_RULE })),
    ];
    const standings = answers.map(({ discovery }) => discovery.find((one) => one.name === "other-machine"));
    expect(standings).toEqual(standings.map(() => standings[0]));
    const [standing] = standings;
    if (!standing) throw new Error(`${asker.language} says nothing of the plugin`);
    return { told: answers.map(({ discovery: _, ...rest }) => rest), suites, standing };
  }

  test("a refresh by its own function and by a question's is followed by the same suite runs, whose plugin may then be lost", async () => {
    const reached: object[][] = [];
    for (const sdk of all.sdks) {
      for (const way of ["its own function", "a question"]) {
        const own = { dir: here.copy(), discovery: [plugin()], since: SINCE };
        const { dir, discovery } = own;
        const before = await document(sdk, ask("test_suites", own));
        expect(before.discovery[1]).toMatchObject({ state: "unavailable", reason: "not-yet-reached" });
        expect(before.total).toBe(4);
        if (way === "a question") await document(sdk, ask("test_cases", { ...own, refresh: true }));
        else await document(sdk, ask("test_refresh", { dir, discovery }));

        const after = await listed(sdk, own);
        expect(after.standing).toMatchObject({ state: "ok", reason: null });
        const sources = after.suites.rows.map((row) => row.discovered_by);
        expect(sources).toEqual([...Array(4).fill("local"), "other-machine", "other-machine"]);
        reached.push(after.told);

        const lost = { ...own, discovery: [plugin("--as", "unreachable")] };
        const refresh = await document(sdk, ask("test_refresh", { dir, discovery: lost.discovery }));
        const still = await listed(sdk, lost);
        expect(still.told).toEqual(after.told);
        expect(still.standing).toMatchObject({ state: "unavailable", last_reached: after.standing.last_reached });
        expect(still.standing.reason).not.toBe("not-yet-reached");
        expect(refresh.discovery.slice(1)).toEqual([still.standing]);
      }
    }
    const printed = await listed(all.cli, { dir: here.history, discovery: [plugin()], since: SINCE });
    expect(reached).toEqual(reached.map(() => printed.told));
  });
});

test("the history directory and the plugins are the same by argument, environment and user-level file, the argument first", async () => {
  const none = { dir: here.at("nothing-here"), discovery: [] };
  const given = { dir: here.history, discovery: [plugin()] };
  const wanted = await document(all.cli, ask("test_suites", { ...given, since: SINCE }));
  expect(wanted.total).toBe(6);
  const empty = await document(all.cli, ask("test_suites", { ...none, since: SINCE }));
  expect(empty.total).toBe(0);
  const variables = ({ dir, discovery }: typeof none | typeof given) => ({
    ...here.env,
    LLMLINT_TEST_HISTORY__DIR: dir,
    LLMLINT_TEST_HISTORY__DISCOVERY: JSON.stringify(discovery),
  });
  const layers = [
    { name: "environment", env: variables(given), file: none, options: {} },
    { name: "user-level file", env: here.env, file: given, options: {} },
    { name: "argument over both", env: variables(none), file: none, options: given },
    { name: "empty argument over both", env: variables(given), file: given, options: none, answer: empty },
  ];
  for (const { name, env, file, options, answer = wanted } of layers) {
    here.configure(file);
    const layered = askers(env);
    try {
      for (const asker of [layered.cli, ...layered.sdks]) {
        const said = await document(asker, ask("test_suites", { ...options, since: SINCE }));
        expect({ name, language: asker.language, said }).toEqual({ name, language: asker.language, said: answer });
      }
    } finally {
      layered.stop();
      here.configure();
    }
  }
});

test("a plugin's entry has every member the settings' schema gives one", () => {
  const schema = JSON.parse(readFileSync(join(ROOT, "llmlint-test/schemas/llmlint-test.schema.json"), "utf8"));
  expect(Object.keys(plugin()).sort()).toEqual(Object.keys(schema.$defs.DiscoveryPlugin.properties).sort());
});
