// How a view fares when an answer is late, partial, old or lost: what it keeps, asks again and withdraws.
import { expect, setSystemTime, test } from "bun:test";
import { createAnswers, type FixtureHistory, RULES, RUN, testExample, workshopHistory } from "@llmlint/ui-fixtures";
import { createHttpSource, type HistoryList, LlmlintDataProvider } from "../src/data/index.ts";
import { RuleHistory } from "../src/history/index.ts";
import { RuleCard } from "../src/rules/index.ts";
import { DiffView, RunList, RunView } from "../src/runs/index.ts";
import { checkOf, KEYWORDS, type Schema } from "../src/shared/check.ts";
import type { Fetch } from "../src/shared/http.ts";
import { createHttpTestSource } from "../src/tests/index.ts";
import { RunConversation } from "../src/transcript/index.ts";
import { appears, cleanup, happen, press, render, settle, words } from "./render.tsx";
import { answering } from "./server.ts";

const history: FixtureHistory = workshopHistory();
const answerTo = (path: string): HistoryList =>
  JSON.parse(createAnswers(history)({ method: "GET", path, body: undefined }).body);
const wait = (ms: number) => setSystemTime(new Date(Date.now() + ms));
const rows = (page: ParentNode) => page.querySelectorAll("tbody tr.llmlint-table-row").length;

const listOver = (fetch: Fetch, autoRefresh = true) => (
  <LlmlintDataProvider source={createHttpSource({ baseUrl: "/api", fetch })} autoRefresh={autoRefresh}>
    <RunList controls={false} query={{ limit: 2 }} />
  </LlmlintDataProvider>
);

test("a next page that fails keeps the pages before it, and is read when asked for again", async () => {
  const { fetch } = answering(history);
  let lost = true;
  const page = await render(
    listOver(async (input, init) => {
      if (lost && input.includes("cursor")) throw new Error("connection lost");
      return fetch(input, init);
    }),
  );
  await press(page, "Show more");
  expect(rows(page)).toBe(2);
  expect(words(page.querySelector('[role="alert"]'))).toContain("Could not read the runs again");
  lost = false;
  await press(page, "Show more");
  expect(rows(page)).toBe(4);
  expect(page.querySelector('[role="alert"]')).toBeNull();
});

test("coming back asks again for every page shown, and a failure part of the way keeps them all", async () => {
  const { fetch, asked } = answering({ ...history, runs: [...history.runs] });
  let lost = false;
  const page = await render(
    listOver(async (input, init) => {
      if (lost && input.includes("cursor")) throw new Error("connection lost");
      return fetch(input, init);
    }),
  );
  await press(page, "Show more");
  const back = async () => {
    wait(60_000);
    await happen(() => document.dispatchEvent(new Event("visibilitychange")));
  };
  asked.length = 0;
  await back();
  expect(asked.map(({ path }) => path)).toEqual(["/runs?limit=2", "/runs?limit=2&cursor=after-2"]);
  expect(rows(page)).toBe(4);
  lost = true;
  await back();
  expect(rows(page)).toBe(4);
  expect(words(page.querySelector('[role="alert"]'))).toContain("connection lost");
});

for (const [what, view, asking, kept] of [
  ["the rule", <RuleCard key="rule" rule={RULES.errors.id} />, "/rules?", RULES.errors.description],
  ["the diff", <DiffView key="diff" run={RUN.six} />, "/diff?", "Payment failed"],
  [
    "the conversation",
    <RunConversation key="told" run={RUN.six} index={0} />,
    "/conversation?",
    "Answer with the JSON",
  ],
] as const) {
  test(`${what}, shown alone, stays where asking again loses it, which is said and can be asked again`, async () => {
    const { fetch } = answering(history);
    let lost = false;
    const source = createHttpSource({
      baseUrl: "/api",
      fetch: async (input, init) => {
        if (lost && input.includes(asking)) throw new Error("connection lost");
        return fetch(input, init);
      },
    });
    const page = await render(<LlmlintDataProvider source={source}>{view}</LlmlintDataProvider>);
    expect(words(page)).toContain(kept);
    expect(page.querySelector('[role="alert"]')).toBeNull();
    lost = true;
    wait(60_000);
    await happen(() => window.dispatchEvent(new Event("focus")));
    expect(words(page.querySelector('[role="alert"]'))).toContain(`Could not read ${what} again: `);
    expect(words(page)).toContain(kept);
    lost = false;
    await press(page, "Try again");
    expect(page.querySelector('[role="alert"]')).toBeNull();
    expect(words(page)).toContain(kept);
  });
}

test("a list grown shorter shows what there is now", async () => {
  const shrinking = { ...history, runs: history.runs.slice(0, 5) };
  const { fetch } = answering(shrinking);
  const page = await render(listOver(fetch));
  await press(page, "Show more");
  expect(rows(page)).toBe(4);
  shrinking.runs = shrinking.runs.slice(0, 1);
  wait(60_000);
  await happen(() => window.dispatchEvent(new Event("focus")));
  expect(rows(page)).toBe(1);
  expect(words(page)).not.toContain("Show more");
});

test("a hidden page, and one told not to, ask nothing on their own", async () => {
  const { fetch, asked } = answering(history);
  await render(listOver(fetch, false));
  wait(60_000);
  await happen(() => window.dispatchEvent(new Event("focus")));
  expect(asked).toHaveLength(1);
  await cleanup();
  await render(listOver(fetch));
  expect(asked).toHaveLength(2);
  Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" });
  try {
    wait(60_000);
    await happen(() => document.dispatchEvent(new Event("visibilitychange")));
    expect(asked).toHaveLength(2);
  } finally {
    Reflect.deleteProperty(document, "visibilityState");
  }
});

test("a view returned to shows its answer at once, and asks again only once that is old", async () => {
  const { fetch, asked } = answering(history);
  const source = createHttpSource({ baseUrl: "/api", fetch });
  let show = (_: boolean): void => undefined;
  const { useState } = await import("react");
  function Switched() {
    const [shown, setShown] = useState(true);
    show = setShown;
    return shown ? <RunView id={RUN.whole} /> : "elsewhere";
  }
  const page = await render(
    <LlmlintDataProvider source={source}>
      <Switched />
    </LlmlintDataProvider>,
  );
  const leaveAndReturn = async () => {
    await happen(() => show(false));
    await happen(() => show(true));
    expect(words(page)).toContain("0 of 1 failed");
  };
  await leaveAndReturn();
  expect(asked).toHaveLength(1);
  wait(6_000);
  await leaveAndReturn();
  expect(asked).toHaveLength(2);
});

test("a question nobody waits for any more is withdrawn, and asked anew when next wanted", async () => {
  const { fetch } = answering(history);
  const signals: AbortSignal[] = [];
  const slow: Fetch = (input, init) =>
    new Promise((done, failed) => {
      const { signal } = init ?? {};
      if (signal) signals.push(signal);
      signal?.addEventListener("abort", () => failed(new Error("withdrawn")));
      setTimeout(() => done(fetch(input, init)), 60);
    });
  const source = createHttpSource({ baseUrl: "/api", fetch: slow });
  let choose = (_: string): void => undefined;
  const { useState } = await import("react");
  function Chosen() {
    const [id, setId] = useState<string>(RUN.whole);
    choose = setId;
    return <RunView id={id} />;
  }
  const page = await render(
    <LlmlintDataProvider source={source}>
      <Chosen />
    </LlmlintDataProvider>,
  );
  await happen(() => choose(RUN.dozen));
  expect(signals.map((signal) => signal.aborted)).toEqual([true, false]);
  await happen(() => choose(RUN.whole));
  await appears("the run chosen last", () => words(page).includes("0 of 1 failed"));
  expect(page.querySelector('[role="alert"]')).toBeNull();
});

test("links that cannot be asked for again leave the rows as they are", async () => {
  const { fetch } = answering({ ...history, links: { pendingFor: 9 } });
  let asks = 0;
  const page = await render(
    listOver(async (input, init) => {
      asks += 1;
      if (asks > 1) throw new Error("connection lost");
      return fetch(input, init);
    }),
  );
  await appears("a second ask", () => asks > 1);
  await settle(20);
  expect(asks).toBe(2);
  expect(rows(page)).toBe(2);
  expect(page.querySelector('[role="alert"]')).toBeNull();
});

test("a filter keeps the last answer until the next is there, and another rule's never", async () => {
  const { fetch } = answering(history);
  let held: Promise<unknown> = Promise.resolve();
  const source = createHttpSource({
    baseUrl: "/api",
    fetch: async (input, init) => held.then(() => fetch(input, init)),
  });
  let choose = (_: string): void => undefined;
  const { useState } = await import("react");
  function Chosen() {
    const [rule, setRule] = useState(RULES.errors.id);
    choose = setRule;
    return <RuleHistory rule={rule} />;
  }
  const page = await render(
    <LlmlintDataProvider source={source}>
      <Chosen />
    </LlmlintDataProvider>,
  );
  expect(words(page)).toContain("Reason of evaluation 1.");
  let release = (): void => undefined;
  held = new Promise<void>((done) => {
    release = done;
  });
  const outcome = page.querySelector<HTMLSelectElement>('select[aria-label="Outcome"]');
  await happen(() => {
    if (!outcome) return;
    outcome.value = "fail";
    outcome.dispatchEvent(new Event("change", { bubbles: true }));
  });
  expect(words(page)).toContain("Reason of evaluation 2.");
  expect(page.querySelector("table")?.getAttribute("aria-busy")).toBe("true");
  await happen(() => choose(RULES.links.id));
  expect(words(page)).not.toContain("Reason of evaluation");
  await happen(release);
  expect(words(page)).toContain("Link reason 1.");
});

test("a conversation of records no turn can be drawn from says so, whatever is wrong with them", async () => {
  const [told] = history.conversations[RUN.six] ?? [];
  const [record] = told?.records ?? [];
  if (!told || typeof record !== "object") throw new Error("the workshop holds a conversation");
  const broken = [
    { type: "incomplete" },
    "text",
    { ...record, events: [null] },
    { ...record, events: [{ index: 0, kind: 7 }] },
    { ...record, usage: { input_tokens: "many" } },
    { ...record, text: { rich: true } },
    { ...record, labels: { team: 1 } },
  ];
  const page = await render(<RunConversation conversation={{ ...told, records: broken }} />);
  expect(words(page)).toContain("The conversation’s records cannot be read.");
  // One good record among them is still a turn to read.
  const mixed = await render(<RunConversation conversation={{ ...told, records: [...broken, record] }} />);
  expect(words(mixed)).toContain("README.md still says 20 lines");
});

test("an answer is refused for anything its schema does not allow, however deep, with where it is", async () => {
  const run = history.runs.find((each) => each.id === RUN.six);
  const [row] = answerTo("/runs?limit=1").rows;
  const list = answerTo("/runs?limit=1");
  const [outcome] = run?.outcomes ?? [];
  if (!run || !row || !outcome) throw new Error("the workshop holds runs");
  const runs = (change: object) => ["runs", { ...list, rows: [{ ...row, ...change }] }] as const;
  const one = (change: object) => ["run", { ...run, ...change }] as const;
  const wrong = [
    [runs({ counts: { ...row.counts, fail: -1 } }), "rows[0].counts.fail"],
    [runs({ counts: { ...row.counts, pass: 1.5 } }), "rows[0].counts.pass"],
    [runs({ timestamp: "yesterday" }), "rows[0].timestamp"],
    [runs({ labels: { team: 3 } }), "rows[0].labels.team"],
    [runs({ labels: { "a team": "x" } }), "rows[0].labels.a team"],
    [["runs", { ...list, rows: null }], "rows"],
    [one({ outcomes: [{ ...outcome, outcome: "maybe" }] }), "outcomes[0].outcome"],
    [
      one({ outcomes: [{ ...outcome, violations: [{ file: "a", line: "1", end_line: null, message: null }] }] }),
      "outcomes[0].violations[0].line",
    ],
    [one({ rule_set: { ...run.rule_set, rules: [{}] } }), "rule_set.rules[0].id"],
  ] as const;
  const query = { id: "x", suite: "s", case: "c" };
  const sourceOf = (body: unknown) => ({ baseUrl: "/api", fetch: async () => new Response(JSON.stringify(body)) });
  for (const [[question, body], at] of wrong) {
    expect(createHttpSource(sourceOf(body))[question](query), at).rejects.toThrow(`another shape, at ${at}`);
  }
  // llmlint's own document within one of llmlint-test's is held to llmlint's schema.
  const lint = { ...testExample("test-lint"), run: { ...run, exit_code: "1" } };
  expect(createHttpTestSource(sourceOf(lint)).run(query)).rejects.toThrow("another shape, at run.exit_code");
  const { expectations = [] } = testExample("test-suite").cases[0] ?? {};
  const suite = testExample("test-suite");
  const [ran] = suite.cases;
  const odd = { ...suite, cases: [{ ...ran, expectations: [{ ...expectations[0], kind: "at", expected: "line 3" }] }] };
  expect(createHttpTestSource(sourceOf(odd)).suite(query)).rejects.toThrow("cases[0].expectations[0].expected");
});

/** For each keyword a check may be given: a schema of it, a value that fits and one that does not. */
const HELD: { readonly [Keyword in keyof Required<Schema>]: readonly [Schema, unknown, unknown] } = {
  $ref: [{ $ref: "#/$defs/Word" }, "a", 1],
  type: [{ type: "string" }, "a", 1],
  const: [{ const: "a" }, "a", "b"],
  enum: [{ enum: ["a"] }, "a", "b"],
  pattern: [{ pattern: "^a$" }, "a", "b"],
  minimum: [{ minimum: 1 }, 1, 0],
  required: [{ required: ["a"] }, { a: 1 }, {}],
  properties: [{ properties: { a: { type: "string" } } }, { a: "a" }, { a: 1 }],
  patternProperties: [{ patternProperties: { "^a": {} } }, { ab: 1 }, { b: 1 }],
  items: [{ items: { type: "string" } }, ["a"], [1]],
  anyOf: [{ anyOf: [{ type: "string" }, { type: "null" }] }, null, 1],
  oneOf: [{ oneOf: [{ type: "string" }, { type: "null" }] }, null, 1],
  "x-llmlint-schema": [{ "x-llmlint-schema": "word" }, "a", 1],
};

test("a check holds a value to every keyword the generated schemas may keep", () => {
  expect(Object.keys(HELD).sort()).toEqual(Object.keys(KEYWORDS).sort());
  const word: Schema = { type: "string" };
  for (const [keyword, [schema, fits, not]] of Object.entries(HELD)) {
    const check = checkOf(schema, { Word: word }, () => checkOf(word));
    expect(check(fits, ""), keyword).toBeUndefined();
    expect(check(not, ""), keyword).toBeString();
  }
});
