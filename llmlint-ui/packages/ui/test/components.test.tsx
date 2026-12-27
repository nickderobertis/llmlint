// What single components say of missing facts, failed reads and records that hold markup.
import { expect, setSystemTime, test } from "bun:test";
import {
  BRAND_EXAMPLES,
  BRAND_RULES,
  bigPatch,
  example,
  OLD_ERRORS,
  PAYMENT_PATCH,
  RULES,
  RUN,
  source,
  testExample,
  withSources,
  workshopHistory,
} from "@llmlint/ui-fixtures";
import type { ReactNode } from "react";
import { renderToString } from "react-dom/server";
import {
  createHttpSource,
  createStaticSource,
  type HistoryRule,
  type HistoryRun,
  LlmlintDataProvider,
  type LlmlintDataSource,
} from "../src/data/index.ts";
import { LlmlintExplorer } from "../src/explorer/index.ts";
import { OutcomeStrip, RuleHistory, RuleVersions } from "../src/history/index.ts";
import { RuleCard, RuleList, RuleSetView } from "../src/rules/index.ts";
import { DiffView, OutcomeList, RunList, RunView } from "../src/runs/index.ts";
import {
  CaseList,
  CaseView,
  createHttpTestSource,
  createStaticTestSource,
  LlmlintTestDataProvider,
  RuleExamples,
  RuleTestHistory,
  SuiteList,
  SuiteView,
  type TestCase,
} from "../src/tests/index.ts";
import { RunConversation } from "../src/transcript/index.ts";
import { appears, choose, cleanup, enter, happen, press, render, type, words } from "./render.tsx";
import { answering } from "./server.ts";

const MARKUP = '<img src="x" onerror="globalThis.ran = true"><b>bold</b>';
const history = workshopHistory();
const found = history.runs.find((run) => run.id === RUN.six);
if (!found) throw new Error("the workshop holds a run of every outcome");
const six: HistoryRun = found;

const evaluationsOf = (change: Partial<HistoryRule> = {}): HistoryRule => ({ ...example("history-rule"), ...change });

test("facts nobody recorded say so", async () => {
  const bare = example("history-run.outcomes-only");
  const page = await render(<RunView run={bare} />);
  expect(words(page)).toContain("Not recorded");
  expect(words(page)).toContain("Rule set not recorded");
  const conversation = example("history-conversation");
  const unheld = await render(
    <RunConversation
      conversation={{
        ...conversation,
        conversation: { ...conversation.conversation, harness: null, model: null, state: "not-recorded" },
        records: null,
        unavailable: "not-recorded",
      }}
    />,
  );
  expect(words(unheld)).toContain("Model: Not recorded");
  await press(unheld, "How to record conversations");
  expect(words(unheld.querySelector('[role="tooltip"]'))).toContain("history = true");
  const evaluation = evaluationsOf().evaluations[0];
  if (!evaluation) throw new Error("the example holds evaluations");
  const unsaid = await render(
    <RuleHistory
      history={evaluationsOf({
        evaluations: [{ ...evaluation, repository: null, diff: null, rationale: null, definition_digest: null }],
      })}
    />,
  );
  expect(words(unsaid.querySelector("tbody tr"))).toMatch(/Not recorded.*No diff.*Passed.*Not recorded.*Not recorded/);
});

test("an empty history says so, wherever it stands", async () => {
  const counts = { pass: 0, fail: 0, not_relevant: 0, skipped: 0, ignored: 0, errored: 0 };
  const page = await render(
    <>
      <RuleHistory history={evaluationsOf({ evaluations: [], counts, total: 0 })} />
      <RuleVersions versions={[]} />
      <OutcomeStrip evaluations={[]} />
      <RunList runs={[]} />
      <RuleList rules={[]} />
      <RuleSetView rules={[]} />
      <CaseList cases={[]} />
      <SuiteList suites={[]} />
    </>,
  );
  for (const said of [
    "None passed or failed",
    "No evaluations in these dates",
    "No wording recorded",
    "No runs in these dates",
    "No rules recorded",
    "No rules here",
    "No test cases recorded",
    "No suite runs in these dates",
  ]) {
    expect(words(page)).toContain(said);
  }
});

test("a read that fails shows its words, and is asked again when a person says", async () => {
  const { fetch } = answering(history);
  let broken: (() => Response | Promise<Response>) | undefined;
  const live = createHttpSource({ baseUrl: "/api", fetch: async (input, init) => broken?.() ?? fetch(input, init) });
  const says = async (answer: () => Response | Promise<Response>, expected: string) => {
    broken = answer;
    const page = await render(
      <LlmlintDataProvider source={live}>
        <RunView id={RUN.six} />
      </LlmlintDataProvider>,
    );
    expect(words(page.querySelector('[role="alert"]'))).toContain(expected);
    broken = undefined;
    await press(page, "Try again");
    expect(words(page)).toContain("2 of 4 failed");
  };
  const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
  await says(() => json({ error: { code: "not-found", message: "no such run here" } }, 404), "no such run here");
  await says(() => json({}, 500), "/api/run answered 500");
  await says(() => new Response("<html>"), "answered 200 with no JSON");
  await says(() => json({ schema_version: 1 }), "answered a document of another shape");
  await says(() => json({ ...six, schema_version: 9 }), "a document of version 9, and this page reads version 1");
  await says(() => Promise.reject(new Error("connection refused")), "Could not reach /api/run: connection refused");
});

test("markup in a record is text, wherever a record is shown", async () => {
  const rule = { ...RULES.errors, name: MARKUP, description: MARKUP };
  const outcome = six.outcomes.find((each) => each.rule_id === rule.id);
  if (!outcome || !six.diff) throw new Error("the workshop judged this rule");
  const run: HistoryRun = {
    ...six,
    errors: [MARKUP],
    rule_set: six.rule_set && { ...six.rule_set, rules: [rule] },
    outcomes: [
      { ...outcome, rationale: MARKUP, violations: [{ file: MARKUP, line: 1, end_line: null, message: MARKUP }] },
    ],
  };
  const patch = `--- a/x.unknown\n+++ b/x.unknown\n@@ -1 +1 @@\n-old\n+${MARKUP}\n`;
  const told = testExample("test-case");
  const [ran] = told.runs;
  const page = await render(
    <>
      <RunView run={run} diff={{ schema_version: 1, run: run.id, diff: six.diff, patch, unavailable: null }} />
      <RuleCard rule={rule} />
      <LlmlintTestDataProvider source={createStaticTestSource({ examples: BRAND_EXAMPLES })}>
        <CaseView case={{ ...told, name: MARKUP, subject: MARKUP, runs: ran ? [{ ...ran, reason: MARKUP }] : [] }} />
      </LlmlintTestDataProvider>
    </>,
  );
  expect(page.querySelector("img, b > b")).toBeNull();
  expect(page.textContent?.split(MARKUP).length).toBeGreaterThan(9);
  expect("ran" in globalThis).toBe(false);
});

test("only an http or https address is a link", async () => {
  for (const url of ["javascript:alert(1)", "file:///etc/passwd", "data:text/html,x", "not an address", null]) {
    const page = await render(<RuleCard rule={{ ...RULES.money, url, source: { ...RULES.money.source, url } }} />);
    expect(page.querySelector("a")).toBeNull();
    expect(words(page)).toContain("llmlint.yml:5");
  }
  const page = await render(<RuleCard rule={RULES.money} />);
  expect(page.querySelector("a")?.getAttribute("href")).toBe(RULES.money.url);
  expect(page.querySelector("a")?.getAttribute("rel")).toBe("noreferrer noopener");
});

test("a rule card gives what its rule covers, when it is judged, by whom and what changed it", async () => {
  const page = await render(
    <>
      <RuleCard rule={{ ...RULES.errors, relevance: "the change adds an error", judges: 3, agent: "specialist" }} />
      <RuleCard rule={{ ...RULES.money, relevance: false, files: { include: [], exclude: [] } }} level={2}>
        beneath
      </RuleCard>
      <RuleCard
        rule={{
          ...OLD_ERRORS,
          source: { ...OLD_ERRORS.source, version: null, ref: "main", path: null, repository: null },
        }}
      />
    </>,
  );
  expect(words(page)).toContain("When: the change adds an error, by 3 judges, by the agent specialist");
  expect(words(page)).toContain("Never");
  expect(words(page)).toContain("Every file");
  expect(words(page)).toContain("beneath");
  expect(words(page)).toContain("plugin at main");
});

test("a run view refuses a count of failures that is no whole number of at least 1", () => {
  for (const initialFailures of [0, -1, 1.5, Number.NaN]) {
    expect(() => RunView({ run: six, initialFailures })).toThrow(/whole number of at least 1/);
  }
});

test("each part a run cannot give says why, naming the source that holds it", async () => {
  const diff = { schema_version: 1 as const, run: six.id, diff: six.diff, patch: null };
  const reasons = [
    ["not-recorded", "The diff’s text was not kept."],
    ["missing", "The diff’s text is gone: its record was removed."],
    ["unreadable", "The diff’s text cannot be read: its record is damaged."],
    ["unreachable", "The diff’s text is held by the source archive, which cannot be reached now."],
  ] as const;
  for (const [unavailable, said] of reasons) {
    const page = await render(<DiffView diff={{ ...diff, unavailable }} source="archive" />);
    expect(words(page)).toContain(said);
    expect(words(page)).toContain("src/checkout/payment.tsx +8 −2");
  }
  const unnamed = await render(<DiffView diff={{ ...diff, unavailable: "unreachable" }} />);
  expect(words(unnamed)).toContain("held by a source that cannot be reached now");
  const whole = await render(<DiffView diff={{ ...diff, diff: null, unavailable: null }} />);
  expect(words(whole)).toContain("This run judged whole files, so it has no diff.");
});

test("a source other than this machine is named with each reason it may be unavailable for", async () => {
  const reasons = [
    ["not-yet-reached", "it has not been asked yet"],
    ["not-started", "its program could not be started"],
    ["crashed", "its program stopped before it answered"],
    ["timed-out", "it timed out"],
    ["invalid-answer", "its answer could not be read"],
    ["unsupported-version", "it answers in a version that cannot be read here"],
    ["config", "the variables A and B are not set"],
    ["unavailable", "the service behind it cannot be reached"],
  ] as const;
  const discovery = reasons.map(([reason]) =>
    source(reason, {
      state: "unavailable",
      reason,
      missing_env: reason === "config" ? ["A", "B"] : [],
      last_reached: null,
    }),
  );
  const page = await render(<RunList runs={[]} discovery={discovery} />);
  for (const [, said] of reasons) expect(words(page)).toContain(`is unavailable: ${said}. It was never reached.`);
});

test("a static source answers of its rules alone, and refuses a history", async () => {
  const held = createStaticSource({ ruleSet: BRAND_RULES });
  const found = await held.rules({ search: "GARDEN" });
  expect(found.rows.map((row) => row.definition.name)).toEqual(["name_the_garden"]);
  expect((await held.rules({ source: "another" })).rows).toEqual([]);
  expect(held.overview({})).rejects.toThrow("This page holds the rules alone");
  const examples = createStaticTestSource({ examples: BRAND_EXAMPLES });
  expect(examples.usage()).rejects.toThrow("This page holds examples alone");
  expect(await examples.availability()).toEqual({ state: "absent", version: null, needs: null });
  const page = await render(
    <LlmlintDataProvider source={held}>
      <RuleCard rule={BRAND_RULES.rules[0]?.id ?? ""} />
      <RuleCard rule="nothing" />
      <RuleSetView />
    </LlmlintDataProvider>,
  );
  expect(words(page)).toContain("No rule is recorded under nothing");
  expect(page.querySelectorAll("article")).toHaveLength(5);
});

test("a view with neither its document nor a source says what it needs", () => {
  const drawn = (node: ReactNode) => () => renderToString(node);
  expect(drawn(<RuleHistory />)).toThrow("RuleHistory needs the id of a rule, or its history");
  expect(drawn(<RuleTestHistory />)).toThrow("RuleTestHistory needs the id of a rule, or its evaluations");
  expect(drawn(<RunView id="any" />)).toThrow("An llmlint view needs its document, or an LlmlintDataProvider above it");
  expect(drawn(<CaseList />)).toThrow("A test view needs its document, or an LlmlintTestDataProvider above it");
});

test("components take their documents directly, with no source at all", async () => {
  const suite = testExample("test-suite.errored");
  const page = await render(
    <>
      <RunList runs={example("history-list").rows} discovery={example("history-list").discovery} />
      <RuleList rules={example("history-rules").rows} />
      <CaseList cases={testExample("test-cases").rows} />
      <SuiteList suites={testExample("test-suites").rows} selected={suite.id} />
      <SuiteView suite={{ ...suite, finished: null, llmlint_version: null }} />
      <RuleTestHistory evaluations={testExample("test-evaluations")} />
      <RuleExamples rule="none" examples={BRAND_EXAMPLES} />
    </>,
  );
  const [first] = page.querySelectorAll('table[aria-label^="Test cases"] tbody tr');
  expect(words(first)).toContain("refund taken as text");
  expect(words(page)).toContain("Never finished");
  expect(words(page)).toContain("Ended before llmlint judged it: opening the snapshot failed");
  expect(words(page)).toContain("No examples");
});

test("a case with no run in reach of llmlint shows the words at its places", async () => {
  const told = testExample("test-case");
  const [ran] = told.runs;
  if (!ran) throw new Error("the example case ran");
  const never: TestCase = { ...told, runs: [{ ...ran, lint_run: null, passed: false, reason: null }] };
  const page = await render(
    <LlmlintTestDataProvider source={createStaticTestSource({ examples: BRAND_EXAMPLES })}>
      <CaseView case={never} />
    </LlmlintTestDataProvider>,
  );
  expect(words(page.querySelector("pre"))).toBe("0.029");
  expect(words(page)).toContain("Ended before llmlint judged it. Why was not recorded.");
  expect(words(page)).toContain("No run of this case reached llmlint");
});

test("links still being made are asked for again, and fill in", async () => {
  const { fetch, asked } = answering({ ...history, links: { pendingFor: 1 } });
  const page = await render(
    <LlmlintDataProvider source={createHttpSource({ baseUrl: "/api", fetch })}>
      <RunList controls={false} query={{ limit: 3, label: ["branch=a", "team=b"] }} />
    </LlmlintDataProvider>,
  );
  expect(page.querySelectorAll("tbody tr")).toHaveLength(3);
  expect(page.querySelectorAll('a[href^="https:"]')).toHaveLength(0);
  await appears("the links", () => page.querySelectorAll('a[href^="https:"]').length > 0);
  expect(page.querySelectorAll('a[href^="https:"]')).toHaveLength(3);
  expect(asked.map(({ path }) => path)).toEqual(Array(2).fill("/runs?limit=3&label=branch%3Da&label=team%3Db"));
});

test("a person who returns to the page is shown what is new, and not twice in a moment", async () => {
  const { fetch, asked } = answering(history);
  await render(
    <LlmlintDataProvider source={createHttpSource({ baseUrl: "/api", fetch })}>
      <RunList controls={false} query={{ limit: 1 }} />
    </LlmlintDataProvider>,
  );
  expect(asked).toHaveLength(1);
  await happen(() => window.dispatchEvent(new Event("focus")));
  expect(asked).toHaveLength(1);
  setSystemTime(new Date(Date.now() + 60_000));
  await happen(() => window.dispatchEvent(new Event("focus")));
  expect(asked).toHaveLength(2);
});

test("an answer about llmlint-test that says nothing known is refused, with where it goes wrong", async () => {
  const asks = (body: unknown) =>
    createHttpTestSource({ baseUrl: "/api", fetch: async () => new Response(JSON.stringify(body)) }).availability();
  expect(asks({ state: "starting", version: "9", needs: null })).rejects.toThrow("another shape, at state");
  expect(asks({ state: "absent", version: 9, needs: null })).rejects.toThrow("another shape, at version");
  expect(asks([])).rejects.toThrow("another shape, at the whole");
});

test("the explorer refuses a list of no views, and the test cases' alone without their part", () => {
  const held: LlmlintDataSource = createStaticSource({ ruleSet: BRAND_RULES });
  // A caller in plain JavaScript could give what the type refuses.
  const none = [] as unknown as ["rules"];
  expect(() => LlmlintExplorer({ source: held, views: none })).toThrow("at least one view");
  expect(() => LlmlintExplorer({ source: held, views: ["cases"] })).toThrow("only with `tests`");
});

test("an example shows its lines and reason, opens to its whole diff, and is given whole to a product's own card", async () => {
  const [rule] = BRAND_RULES.rules;
  if (!rule) throw new Error("the brand has rules");
  const page = await render(
    <LlmlintDataProvider source={createStaticSource({ ruleSet: BRAND_RULES })}>
      <LlmlintTestDataProvider source={createStaticTestSource({ examples: BRAND_EXAMPLES })}>
        <RuleExamples rule={rule.id} />
        <RuleExamples
          rule={rule.id}
          renderExample={(shown) => <q>{`${shown.verdict}: ${shown.at[0]?.text} ${shown.lines[0]?.lines.length}`}</q>}
        />
      </LlmlintTestDataProvider>
    </LlmlintDataProvider>,
  );
  expect([...page.querySelectorAll("q")].map(words)).toEqual([
    "pass: Toasted hazelnut, then honey. 5",
    "fail: A soulful journey. 5",
  ]);
  const [passing] = page.querySelectorAll("figure");
  if (!passing) throw new Error("an example is a figure");
  expect(words(passing)).toContain("Two flavours anyone can picture.");
  expect(words(passing)).not.toContain("notes/todo.txt");
  await press(passing, "Whole diff");
  expect(words(passing)).toContain("notes/todo.txt");
  await press(passing, "Show less");
  expect(words(passing)).not.toContain("notes/todo.txt");
});

test("an explanation closes on Escape and on a press elsewhere", async () => {
  const conversation = example("history-conversation");
  const kept = { ...conversation, records: null, unavailable: "not-recorded" as const };
  const page = await render(
    <RunConversation
      conversation={{ ...kept, conversation: { ...conversation.conversation, state: "not-recorded" } }}
    />,
  );
  const open = () => page.querySelector('[role="tooltip"]') !== null;
  const button = page.querySelector("button");
  await happen(() => button?.focus());
  expect(open()).toBe(true);
  await happen(() => document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  expect(open()).toBe(false);
  await press(page, "How to record conversations");
  expect(open()).toBe(true);
  await happen(() => document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })));
  expect(open()).toBe(false);
});

test("a rule set over a live source reads every page of its rules", async () => {
  const { fetch, asked } = answering({ ...history, runs: history.runs.filter((run) => run.id === RUN.many) });
  const page = await render(
    <LlmlintDataProvider source={createHttpSource({ baseUrl: "/api", fetch })}>
      <RuleSetView renderRule={(rule) => <q>{rule.name}</q>} />
    </LlmlintDataProvider>,
  );
  await appears("every page of the rules", () => page.querySelectorAll("q").length >= 114);
  expect(page.querySelectorAll("q")).toHaveLength(114);
  expect(asked).toHaveLength(3);
  const chosen = await render(
    <LlmlintDataProvider source={createHttpSource({ baseUrl: "/api", fetch })}>
      <RuleSetView rules={["rule_113", "no_such_rule", "rule_002"]} />
    </LlmlintDataProvider>,
  );
  await appears("the rules chosen", () => chosen.querySelectorAll("article").length >= 2);
  expect([...chosen.querySelectorAll("article")].map((card) => card.getAttribute("aria-label"))).toEqual([
    "rule_113",
    "rule_002",
  ]);
});

test("what of a long diff is not near stays its own text, and all of it copies as the diff's", async () => {
  // Nothing here is laid out, so nothing past the first lines ever comes near.
  const { IntersectionObserver } = globalThis;
  globalThis.IntersectionObserver = class extends IntersectionObserver {
    override observe() {}
  };
  try {
    const patch = bigPatch();
    const page = await render(
      <DiffView diff={{ schema_version: 1, run: RUN.big, diff: null, patch, unavailable: null }} />,
    );
    const drawn = [...page.querySelectorAll("code")].map(words);
    expect(drawn).toContain('+export const entry0 = lookup("generated entry 0", 0);');
    expect(drawn.filter((line) => line.includes("entry61999"))).toEqual([]);
    expect(page.textContent).toContain('+export const entry61999 = lookup("generated entry 61999", 61999);');
    expect(words(page)).toContain("This file is too large to colour, so it is plain.");
    const [diff] = page.querySelectorAll(".llmlint-diff");
    if (!diff) throw new Error("the diff is drawn");
    getSelection()?.selectAllChildren(diff);
    const copy = new ClipboardEvent("copy", { bubbles: true, cancelable: true, clipboardData: new DataTransfer() });
    await happen(() => diff.dispatchEvent(copy));
    expect(`${copy.clipboardData?.getData("text/plain")}\n` === patch).toBe(true);
    expect(copy.defaultPrevented).toBe(true);
  } finally {
    globalThis.IntersectionObserver = IntersectionObserver;
  }
});

test("an excerpt folds a long place, and says how a moved or binary file changed", async () => {
  const lines = Array.from({ length: 30 }, (_, index) => `+line ${index + 1}`);
  const patch = [
    `--- /dev/null\n+++ b/long.txt\n@@ -0,0 +1,30 @@\n${lines.join("\n")}`,
    "diff --git a/a.png b/a.png\nBinary files a/a.png and b/a.png differ",
    "diff --git a/old.ts b/new.ts\nrename from old.ts\nrename to new.ts\n",
  ].join("\n");
  const [shown] = BRAND_EXAMPLES.examples;
  if (!shown) throw new Error("the brand has examples");
  const place = { path: "long.txt", start: { line: 1, column: null }, end: { line: 30, column: null } };
  const at = [{ ...place, side: "after" as const, text: "" }];
  const examples = { schema_version: 1 as const, examples: [{ ...shown, patch, at }] };
  const page = await render(<RuleExamples rule={shown.rule_id ?? ""} examples={examples} />);
  expect(page.querySelectorAll("code")).toHaveLength(9);
  await press(page, "Show 21 more lines");
  expect(page.querySelectorAll("code")).toHaveLength(30);
  await press(page, "Whole diff");
  expect(words(page)).toContain("a.png +0 −0Binary file");
  expect(words(page)).toContain("old.ts → new.ts +0 −0Moved, with no line changed");
});

test("a rule that was skipped says which of its reasons it was", async () => {
  const [given] = six.outcomes;
  if (!given) throw new Error("the run holds outcomes");
  const skipped = (["no-files", "all-files-ignored", "never-relevant"] as const).map((skip_reason) => ({
    ...given,
    rule_id: skip_reason,
    outcome: "skipped" as const,
    rationale: null,
    votes: null,
    violations: [],
    skip_reason,
  }));
  const page = await render(<OutcomeList run={six.id} outcomes={skipped} />);
  const said = [...page.querySelectorAll("li")].map(words);
  expect(said).toHaveLength(3);
  expect(said[0]).toContain("The change holds no file it covers.");
  expect(said[1]).toContain("Every file it covers is ignored.");
  expect(said[2]).toContain("Its config says never to judge it.");
});

test("a suite run of last year gives its year, and one over within its second how short it was", async () => {
  const suite = testExample("test-suite");
  const long = await render(
    <SuiteView suite={{ ...suite, started: "2025-11-03T09:00:00Z", finished: "2025-11-03T09:02:14Z" }} />,
  );
  expect(words(long)).toMatch(/Nov 3, 2025 \d\d:\d\d/);
  expect(words(long)).toContain("2 min 14 s");
  const short = await render(<SuiteView suite={{ ...suite, finished: suite.started }} />);
  expect(words(short)).toContain("under 1 s");
  expect(words(short)).not.toContain("Never finished");
});

test("storage is told in the largest unit that fits, terabytes at most", async () => {
  const { fetch } = answering(history);
  const usage = example("history-usage");
  for (const [bytes, text] of [
    [999, "999 bytes"],
    [1_000, "1.0 KB"],
    [5_600_000, "5.6 MB"],
    [2_500_000_000, "2.5 GB"],
    [3_200_000_000_000, "3.2 TB"],
    [4_000_000_000_000_000, "4000.0 TB"],
  ] as const) {
    window.location.hash = "/storage";
    const page = await render(
      <LlmlintExplorer
        source={createHttpSource({
          baseUrl: "/api",
          fetch: async (input, init) =>
            input.endsWith("/usage") ? new Response(JSON.stringify({ ...usage, bytes })) : fetch(input, init),
        })}
      />,
    );
    expect(words(page.querySelector('[aria-label="llmlint storage"]'))).toContain(`${text} in `);
    await cleanup();
  }
});

test("an excerpt one line over its fold shows that line rather than a button for it", async () => {
  const [shown] = BRAND_EXAMPLES.examples;
  if (!shown) throw new Error("the brand has examples");
  const lines = Array.from({ length: 10 }, (_, index) => `+line ${index + 1}`);
  const patch = `--- /dev/null\n+++ b/ten.txt\n@@ -0,0 +1,10 @@\n${lines.join("\n")}`;
  const place = { path: "ten.txt", start: { line: 1, column: null }, end: { line: 10, column: null } };
  const at = [{ ...place, side: "after" as const, text: "" }];
  const examples = { schema_version: 1 as const, examples: [{ ...shown, patch, at }] };
  const page = await render(<RuleExamples rule={shown.rule_id ?? ""} examples={examples} />);
  expect(page.querySelectorAll("code")).toHaveLength(10);
  expect(words(page)).not.toContain("more line");
});

test("lists narrow on their own over a source, with no page keeping what they are narrowed to", async () => {
  const { fetch, asked } = answering({ ...withSources(history), runs: history.runs.slice(0, 5) });
  const page = await render(
    <LlmlintDataProvider source={createHttpSource({ baseUrl: "/api", fetch })}>
      <LlmlintTestDataProvider source={createHttpTestSource({ baseUrl: "/api", fetch })}>
        <div id="rules">
          <RuleList />
        </div>
        <div id="history">
          <RuleHistory rule={RULES.secrets.id} />
        </div>
        <div id="cases">
          <CaseList />
        </div>
        <div id="suites">
          <SuiteList />
        </div>
      </LlmlintTestDataProvider>
    </LlmlintDataProvider>,
  );
  const part = (id: string) => page.querySelector(`#${id}`) ?? page;
  await type(part("rules"), "Search rules", "secrets");
  expect(part("rules").querySelectorAll("tbody tr")).toHaveLength(1);
  await choose(part("rules"), "Dates", "365");
  await choose(part("rules"), "Source", "local");
  await choose(part("history"), "Source", "build-server");
  await type(part("cases"), "Search test cases", "nothing like it");
  expect(words(part("cases"))).toContain("No test case matches “nothing like it”");
  await choose(part("cases"), "Source", "test-archive");
  await choose(part("suites"), "Source", "test-archive");
  const paths = asked.map(({ path }) => path);
  expect(paths).toContain("/rules?search=secrets&discovered_by=local&since=2025-07-06T15%3A00%3A00Z");
  expect(paths).toContain(`/rule?id=${encodeURIComponent(RULES.secrets.id)}&discovered_by=build-server`);
  expect(paths).toContain("/tests/cases?search=nothing+like+it&discovered_by=test-archive");
  expect(paths).toContain("/tests/suites?discovered_by=test-archive");
});

test("a run on its own leads from its result to its rules, and from a violation to its line", async () => {
  const diff = { schema_version: 1 as const, run: six.id, diff: six.diff, patch: PAYMENT_PATCH, unavailable: null };
  const marked = { rules: [RULES.errors.id], label: "Judged here" };
  const page = await render(<RunView run={six} diff={diff} initialFailures={1} marked={marked} />);
  await press(page, "Rule set: 8 rules from 2 sources");
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Rule set");
  await press(page, "src/checkout/payment.tsx:87");
  expect(document.activeElement?.textContent).toContain("<RetryIcon />");
  await press(page, "Show the other 1 failed, 1 errored and 1 ignored");
  expect(words(page.querySelector('[aria-label="Failures"]'))).toContain("errors_name_next_actionJudged here");
  const wide = await render(
    <LlmlintDataProvider source={createStaticSource({ ruleSet: BRAND_RULES })}>
      <RunView run={six} diff={diff} fullRunHref="/full" />
    </LlmlintDataProvider>,
  );
  const [place] = wide.querySelectorAll('[aria-label="Where"] a');
  expect(place?.getAttribute("href")).toBe("/full");
});

test("an explanation opens while a pointer is over it, and stays once pressed", async () => {
  const conversation = example("history-conversation");
  const unkept = { ...conversation, records: null, unavailable: "not-recorded" as const };
  const page = await render(
    <RunConversation
      conversation={{ ...unkept, conversation: { ...conversation.conversation, state: "not-recorded" } }}
    />,
  );
  const button = page.querySelector("button");
  if (!button) throw new Error("the explanation has a button");
  const open = () => page.querySelector('[role="tooltip"]') !== null;
  // React hears a pointer entering and leaving as it moves over and out.
  const move = (kind: "over" | "out") =>
    happen(() => button.dispatchEvent(new MouseEvent(`mouse${kind}`, { bubbles: true, relatedTarget: document.body })));
  await move("over");
  expect(open()).toBe(true);
  await move("out");
  expect(open()).toBe(false);
  const pressed = () =>
    happen(() => {
      button.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
      button.focus();
      button.click();
    });
  await pressed();
  await move("out");
  expect(open()).toBe(true);
  await pressed();
  expect(open()).toBe(false);
  await happen(() => {
    button.blur();
    button.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    button.click();
  });
  expect(open()).toBe(true);
  await happen(() => button.focus());
  await happen(() => button.blur());
  expect(open()).toBe(false);
});

test("a diff is coloured where nothing can say what is near, and shows where a file ends with no newline", async () => {
  const { IntersectionObserver } = globalThis;
  Reflect.deleteProperty(globalThis, "IntersectionObserver");
  try {
    const patch = "--- a/x.ts\n+++ b/x.ts\n@@ -1 +1 @@\n-const a = 1;\n+const a = 2;\n\\ No newline at end of file\n";
    const page = await render(
      <DiffView diff={{ schema_version: 1, run: "x", diff: null, patch, unavailable: null }} />,
    );
    const coloured = () => [...page.querySelectorAll(".llmlint-code-keyword")].map(words);
    await appears("the colours of the code", () => coloured().length > 0);
    expect(coloured()).toEqual(["const", "const"]);
    expect(words(page)).toContain("No newline at end of file");
  } finally {
    globalThis.IntersectionObserver = IntersectionObserver;
  }
});

test("typing in a list's search draws none of its rows again, so nothing holds up the letter or its question", async () => {
  const { fetch } = answering(withSources(history));
  let drawn = 0;
  const page = await render(
    <LlmlintDataProvider
      source={createHttpSource({ baseUrl: "/api", fetch })}
      hrefFor={() => "#/somewhere"}
      renderLink={({ href, children }) => {
        drawn += 1;
        return <a href={href}>{children}</a>;
      }}
    >
      <RuleList />
    </LlmlintDataProvider>,
  );
  expect(drawn).toBeGreaterThanOrEqual(page.querySelectorAll("tbody tr").length);
  expect(page.querySelectorAll("tbody tr").length).toBeGreaterThan(2);
  drawn = 0;
  const field = page.querySelector<HTMLInputElement>('input[aria-label="Search rules"]');
  await enter(field, "secrets");
  expect(field?.value).toBe("secrets");
  expect(drawn).toBe(0);
});
