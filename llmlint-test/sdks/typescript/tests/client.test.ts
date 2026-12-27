import { afterAll, beforeAll, expect, setDefaultTimeout, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import * as sdk from "../src/index.ts";

// Each test starts programs, which can take over Bun's 5 s default on a macOS runner.
setDefaultTimeout(60_000);

const EXAMPLES = resolve(import.meta.dir, "../../../tests/fixtures/history_documents");

let folder: string;
beforeAll(() => {
  folder = mkdtempSync(join(tmpdir(), "llmlint-test-sdk-"));
  process.env.STAND_IN_ASKED = join(folder, "asked.json");
  process.env.LLMLINT_TEST_BIN = join(folder, process.platform === "win32" ? "llmlint-test.exe" : "llmlint-test");
  const compile = ["build", "--compile", join(import.meta.dir, "stand-in.ts"), "--outfile"];
  const built = Bun.spawnSync([process.execPath, ...compile, process.env.LLMLINT_TEST_BIN], { cwd: folder });
  if (!built.success) throw new Error(`the stand-in did not compile: ${built.stderr}`);
}, 60_000);
afterAll(() => {
  rmSync(folder, { recursive: true, force: true });
  for (const name of ["LLMLINT_TEST_BIN", "STAND_IN_ASKED", "STAND_IN_ANSWER"]) delete process.env[name];
});

const plugin = { name: "other", command: ["other"] };
const ASKED: [name: string, ask: () => Promise<object>, command: string][] = [
  [
    "rule-examples",
    () => sdk.ruleExamples({ cases: ["split", "add-*"], rule: "small", cwd: "shop", config: "a.yaml" }),
    "examples --rule=small --cwd=shop --config=a.yaml --format=json -- split add-*",
  ],
  ["rule-examples", () => sdk.ruleExamples(), "examples --format=json"],
  [
    "test-suites",
    () => sdk.testSuites({ status: ["failed", "errored"], as_expected: "no", sort: "unexpected", limit: 5 }),
    "history suites --status=failed --status=errored --as-expected=no --sort=unexpected --limit=5 --format=json",
  ],
  // The names of its own come last, over the same setting in `set`.
  [
    "test-suite",
    () => sdk.testSuite("one", { dir: "kept", set: "history.dir=other", discovery: [plugin] }),
    `history suite --set=history.dir=other --set=history.dir="kept" --set=history.discovery=${JSON.stringify([plugin])} --format=json -- one`,
  ],
  [
    "test-cases",
    () => sdk.testCases({ rule: ["small", "docs_hold"], search: "split" }),
    "history cases --rule=small --rule=docs_hold --search=split --format=json",
  ],
  [
    "test-case",
    () => sdk.testCase("split", { repository: "github.com/acme/shop", discovered_by: "local" }),
    "history case --repository=github.com/acme/shop --discovered-by=local --format=json -- split",
  ],
  [
    "test-evaluations",
    () => sdk.testEvaluations({ rule: "small", since: "2026-06-01" }),
    "history evaluations --rule=small --since=2026-06-01 --format=json",
  ],
  ["test-lint", () => sdk.testRun("one", "split"), "history run --format=json -- one split"],
  [
    "test-lint",
    () => sdk.testRun({ session: "judge-1", refresh: true }),
    "history run --session=judge-1 --refresh --format=json",
  ],
  ["test-lint.diff", () => sdk.testDiff("one", "split"), "history diff --format=json -- one split"],
  [
    "test-lint.conversation",
    () => sdk.testConversation("one", "split", 1),
    "history conversation --format=json -- one split 1",
  ],
  [
    "test-refresh",
    () => sdk.testRefresh({ discovery: [], discovered_by: "local" }),
    "history refresh --discovered-by=local --set=history.discovery=[] --format=json",
  ],
  ["test-usage", () => sdk.testUsage(), "history usage --format=json"],
  ["test-prune", () => sdk.testPrune({ keep: 3, yes: true }), "history prune --keep=3 --yes --format=json"],
];

test.each(ASKED)(
  "%s: its function asks its command, gives its document and passes on a refusal",
  async (name, ask, command) => {
    process.env.STAND_IN_ANSWER = join(EXAMPLES, `${name}.json`);
    expect(await ask()).toEqual(JSON.parse(readFileSync(process.env.STAND_IN_ANSWER, "utf8")));
    const asked: string[] = JSON.parse(readFileSync(join(folder, "asked.json"), "utf8"));
    expect(asked.join(" ")).toBe(command);

    process.env.STAND_IN_REFUSAL = "llmlint-test: it says why";
    const refused = await ask().catch((error: unknown) => error);
    delete process.env.STAND_IN_REFUSAL;
    expect(refused).toBeInstanceOf(sdk.LlmlintTestError);
    expect(refused).toMatchObject({ name: "LlmlintTestError", message: "llmlint-test: it says why", exitCode: 2 });
  },
);

test("an llmlint document inside its own is held to its own schema", async () => {
  process.env.STAND_IN_ANSWER = join(folder, "altered.json");
  const altered = JSON.parse(readFileSync(join(EXAMPLES, "test-lint.json"), "utf8"));
  altered.run.id = 7;
  await Bun.write(process.env.STAND_IN_ANSWER, JSON.stringify(altered));
  const refused = await sdk.testRun("one", "split").catch((error: unknown) => error);
  expect(refused).toBeInstanceOf(sdk.LlmlintTestError);
  expect(refused).toMatchObject({ exitCode: null, message: expect.stringContaining("it/run/id must be string") });
});

test("an option no question has is refused by name, a `cwd` for a history of every repository among them", async () => {
  const given = { cwd: "shop", refresh: true };
  const refused = await sdk.testUsage(given).catch((error: unknown) => error);
  expect(refused).toMatchObject({ name: "TypeError", message: "no option is named cwd" });
});
