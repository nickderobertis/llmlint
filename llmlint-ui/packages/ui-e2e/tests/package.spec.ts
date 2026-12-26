import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { BRAND_EXAMPLES, BRAND_RULES, example } from "@llmlint/ui-fixtures";
import { expect, test } from "@playwright/test";
import { BARE, PACKAGE, PAGES, run } from "../support/consumer.ts";

const { exports }: { exports: Record<string, unknown> } = JSON.parse(
  readFileSync(join(PACKAGE, "package.json"), "utf8"),
);
/** Every entry point package.json exports as a module. */
const ENTRIES = Object.keys(exports).flatMap((path) =>
  typeof exports[path] === "string" ? [] : [path.replace("./", "")],
);
/** Words no part of the package but `/tests` may hold: they are llmlint-test's own. */
const TESTS_OWN =
  /llmlint-test|test-sdk|\bTestSuite|\bTestCase|\bSuiteRow|\bCaseRun|\bRuleExamples|suite run|test case|\/tests\//i;

/** Run `source` as a module of the consumer in `directory`. */
function answer(directory: string, name: string, source: string): string {
  writeFileSync(join(directory, name), source);
  return run("node", [name], directory);
}

const documents = JSON.stringify({ ruleSet: BRAND_RULES, examples: BRAND_EXAMPLES, run: example("history-run") });

test("each entry point but the transcript imports alone and renders on a server without the optional peer", () => {
  expect(readdirSync(join(BARE, "node_modules"))).not.toContain("@oneharness");
  expect(ENTRIES).toEqual(expect.arrayContaining(["data", "explorer", "tests", "transcript"]));
  for (const entry of ENTRIES.filter((name) => name !== "transcript")) {
    const names = answer(
      BARE,
      `import-${entry}.mjs`,
      `import * as all from "@llmlint/ui/${entry}"; console.log(Object.keys(all).join());`,
    );
    expect(names.trim(), entry).not.toBe("");
  }
  const html = answer(
    BARE,
    "render.mjs",
    `import { createElement as h } from "react";
import { renderToString } from "react-dom/server";
import { createHttpSource, createStaticSource, LlmlintDataProvider } from "@llmlint/ui/data";
import { RuleSetView } from "@llmlint/ui/rules";
import { RunView } from "@llmlint/ui/runs";
import { OutcomeStrip } from "@llmlint/ui/history";
import { createStaticTestSource, LlmlintTestDataProvider, RuleExamples } from "@llmlint/ui/tests";
import { LlmlintExplorer } from "@llmlint/ui/explorer";
const { ruleSet, examples, run } = ${documents};
const rules = h(RuleSetView, { rules: ["give_time_and_heat"] });
const held = h(LlmlintTestDataProvider, { source: createStaticTestSource({ examples }) }, rules, h(RuleExamples, { rule: ruleSet.rules[1].id }));
console.log(renderToString(h(LlmlintDataProvider, { source: createStaticSource({ ruleSet }) }, held)));
console.log(renderToString(h(LlmlintDataProvider, { source: createHttpSource({ baseUrl: "/api" }) }, h(RunView, { run }))));
console.log(renderToString(h(OutcomeStrip, { evaluations: [{ outcome: "pass", timestamp: run.timestamp }] })));
console.log(renderToString(h(LlmlintExplorer, { source: createHttpSource({ baseUrl: "/api" }) })));`,
  );
  expect(html).toContain("Every brewing note has minutes and degrees.");
  expect(html).toContain("Steep until it feels right.");
  expect(html).toContain("docs_match_behavior");
  expect(html).toContain("1 evaluation");
  expect(html).toContain("Overview");
  expect(html).not.toMatch(/<style|<link/);
});

test("the static sources answer what they hold, and refuse a history in words", () => {
  const answers = answer(
    BARE,
    "static.mjs",
    `import { createStaticSource } from "@llmlint/ui/data";
import { createStaticTestSource } from "@llmlint/ui/tests";
const { ruleSet, examples } = ${documents};
const rules = createStaticSource({ ruleSet });
const tests = createStaticTestSource({ examples });
const names = async (query) => (await rules.rules(query)).rows.map((row) => row.definition.name);
const refusal = (asked) => asked.then(() => "answered", (error) => error.message);
console.log(JSON.stringify({
  search: await names({ search: "GARDEN" }),
  rule: await names({ rule: ruleSet.rules[0].id }),
  source: await names({ source: "another" }),
  history: await refusal(rules.runs({})),
  tests: await refusal(tests.cases({})),
  there: (await tests.availability()).state,
}));`,
  );
  expect(JSON.parse(answers)).toEqual({
    search: ["name_the_garden"],
    rule: ["say_the_flavour"],
    source: [],
    history: "This page holds the rules alone, with no history of them",
    tests: "This page holds examples alone, with no history of tests",
    there: "absent",
  });
});

test("the transcript needs the optional peer, and with it shows a recorded conversation", () => {
  writeFileSync(join(BARE, "transcript.mjs"), 'import "@llmlint/ui/transcript";');
  expect(() => run("node", ["transcript.mjs"], BARE)).toThrow(/@oneharness\/ui/);
  const html = answer(
    PAGES,
    "transcript.mjs",
    `import { createElement as h } from "react";
import { renderToString } from "react-dom/server";
import { RunConversation } from "@llmlint/ui/transcript";
console.log(renderToString(h(RunConversation, { conversation: ${JSON.stringify(example("history-conversation"))} })));`,
  );
  expect(html).toContain("README.md still says 20 lines, so the rule does not hold.");
  expect(html).toContain("example-model");
});

test("the package type-checks in a project with none of llmlint's or llmlint-test's packages", () => {
  const scoped = readdirSync(join(BARE, "node_modules", "@llmlint"));
  expect(scoped).toEqual(["ui"]);
  const use = `import { createStaticSource, type HistoryRun, LlmlintDataProvider, type RuleSet } from "@llmlint/ui/data";
import { type ExplorerView, LlmlintExplorer } from "@llmlint/ui/explorer";
import { RuleHistory } from "@llmlint/ui/history";
import { RuleSetView } from "@llmlint/ui/rules";
import { RunView } from "@llmlint/ui/runs";
import { createStaticTestSource, RuleExamples, type RuleExamplesDocument, testParts } from "@llmlint/ui/tests";
import "@llmlint/ui/styles.css";
export function Page({ ruleSet, examples, run }: { ruleSet: RuleSet; examples: RuleExamplesDocument; run: HistoryRun }) {
  const source = createStaticSource({ ruleSet });
  const views: [ExplorerView] = ["rules"];
  const text: string | undefined = run.outcomes[0]?.rule_id;
  return (
    <LlmlintDataProvider source={source}>
      <RuleSetView renderRule={(rule) => <RuleExamples rule={rule.id} renderExample={(e) => <b>{e.at[0]?.text}</b>} />} />
      <RunView run={run} initialFailures={3} />
      <RuleHistory rule={text ?? ""} />
      <LlmlintExplorer source={source} tests={testParts(createStaticTestSource({ examples }))} views={views} />
      {/* @ts-expect-error an empty list of views is refused */}
      <LlmlintExplorer source={source} views={[]} />
    </LlmlintDataProvider>
  );
}
`;
  writeFileSync(join(BARE, "page.tsx"), use);
  writeFileSync(join(BARE, "styles.d.ts"), 'declare module "*.css";\n');
  const compilerOptions = {
    strict: true,
    noEmit: true,
    jsx: "react-jsx",
    module: "Preserve",
    moduleResolution: "bundler",
    target: "ES2022",
    lib: ["ES2023", "DOM"],
    skipLibCheck: false,
    types: [],
  };
  writeFileSync(join(BARE, "tsconfig.json"), JSON.stringify({ compilerOptions, files: ["page.tsx", "styles.d.ts"] }));
  const tsc = join(PACKAGE, "..", "..", "..", "node_modules", "typescript", "bin", "tsc");
  expect(run("node", [tsc, "-p", "."], BARE)).toBe("");
});

test("no entry point but the tests' holds code or types of llmlint-test's", () => {
  const dist = join(BARE, "node_modules", "@llmlint", "ui", "dist");
  /** Every file an entry point's own file reaches within the package. */
  const reached = (file: string, seen = new Set<string>()): Set<string> => {
    if (seen.has(file)) return seen;
    seen.add(file);
    for (const [, next = ""] of readFileSync(join(dist, file), "utf8").matchAll(
      /(?:from|import)\s*\(?["']\.\/([^"']+)["']/g,
    )) {
      reached(file.endsWith(".d.mts") ? next.replace(/\.mjs$/, ".d.mts") : next, seen);
    }
    return seen;
  };
  for (const entry of ENTRIES) {
    for (const ending of [".mjs", ".d.mts"]) {
      const files = [...reached(`${entry}${ending}`)];
      const found = files.filter((file) => TESTS_OWN.test(readFileSync(join(dist, file), "utf8")));
      if (entry === "tests") expect(found, entry + ending).not.toEqual([]);
      else expect(found, entry + ending).toEqual([]);
    }
  }
});
