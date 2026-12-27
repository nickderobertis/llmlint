import { afterAll, beforeAll, expect, setDefaultTimeout, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import * as sdk from "../src/index.ts";

// Each test starts programs, which can take over Bun's 5 s default on a macOS runner.
setDefaultTimeout(60_000);

const EXAMPLES = resolve(import.meta.dir, "../../../tests/fixtures/history_documents");

let folder: string;
beforeAll(async () => {
  folder = mkdtempSync(join(tmpdir(), "llmlint-sdk-"));
  process.env.STAND_IN_ASKED = join(folder, "asked.json");
  process.env.LLMLINT_BIN = join(folder, process.platform === "win32" ? "llmlint.exe" : "llmlint");
  const built = Bun.spawnSync(
    [
      process.execPath,
      "build",
      "--compile",
      join(import.meta.dir, "stand-in.ts"),
      "--outfile",
      process.env.LLMLINT_BIN,
    ],
    { cwd: folder },
  );
  if (!built.success) throw new Error(`the stand-in did not compile: ${built.stderr}`);
}, 60_000);
afterAll(() => {
  rmSync(folder, { recursive: true, force: true });
  for (const name of ["LLMLINT_BIN", "STAND_IN_ASKED", "STAND_IN_ANSWER"]) delete process.env[name];
});

const plugin = { name: "other", command: ["other"] };
const ASKED: [name: string, ask: () => Promise<object>, command: string][] = [
  ["rule-set", () => sdk.ruleSet({ config: "a.yml" }), "rules --all --config=a.yml --format=json"],
  [
    "history-overview",
    () => sdk.historyOverview({ discovered_by: "local" }),
    "history overview --discovered-by=local --format=json",
  ],
  [
    "history-list",
    () => sdk.historyRuns({ label: ["a=1", "b=2"], sort: "failed", limit: 5 }),
    "history runs --label=a=1 --label=b=2 --sort=failed --limit=5 --format=json",
  ],
  ["history-run", () => sdk.historyRun("latest"), "history run --format=json -- latest"],
  ["history-diff", () => sdk.historyDiff("latest"), "history diff --format=json -- latest"],
  [
    "history-conversation",
    () => sdk.historyConversation("latest", 1, { dir: "kept" }),
    "history conversation --dir=kept --format=json -- latest 1",
  ],
  [
    "history-rules",
    () => sdk.historyRules({ outcome: ["fail", "errored"] }),
    "history rules --outcome=fail --outcome=errored --format=json",
  ],
  [
    "history-rule",
    () => sdk.historyRule("errors_say", { since: "2026-06-01" }),
    "history rule --since=2026-06-01 --format=json -- errors_say",
  ],
  [
    "history-refresh",
    () => sdk.historyRefresh({ discovery: [plugin] }),
    `history refresh --discovery=${JSON.stringify(plugin)} --format=json`,
  ],
  ["history-usage", () => sdk.historyUsage({ discovery: [] }), "history usage --no-discovery --format=json"],
  ["history-prune", () => sdk.historyPrune({ keep: 3, yes: true }), "history prune --keep=3 --yes --format=json"],
];

test.each(ASKED)(
  "%s: its function asks its command, gives its document and passes on a refusal",
  async (name, ask, command) => {
    process.env.STAND_IN_ANSWER = join(EXAMPLES, `${name}.json`);
    expect(await ask()).toEqual(JSON.parse(readFileSync(process.env.STAND_IN_ANSWER, "utf8")));
    const asked: string[] = JSON.parse(readFileSync(join(folder, "asked.json"), "utf8"));
    expect(asked.join(" ")).toBe(command);

    process.env.STAND_IN_REFUSAL = "llmlint: error: it says why";
    const refused = await ask().catch((error: unknown) => error);
    delete process.env.STAND_IN_REFUSAL;
    expect(refused).toBeInstanceOf(sdk.LlmlintError);
    expect(refused).toMatchObject({ name: "LlmlintError", message: "llmlint: error: it says why", exitCode: 2 });
  },
);

test("another document than the one asked for is refused", async () => {
  process.env.STAND_IN_ANSWER = join(EXAMPLES, "history-usage.json");
  const refused = await sdk.historyRuns().catch((error: unknown) => error);
  expect(refused).toBeInstanceOf(sdk.LlmlintError);
  expect(refused).toMatchObject({ exitCode: null, message: expect.stringContaining("no history-list document") });
});
