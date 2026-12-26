// How a view fares when an answer is late, partial, old or lost: what it keeps, asks again and withdraws.
import { expect, setSystemTime, test } from "bun:test";
import { type FixtureHistory, RULES, RUN, workshopHistory } from "@llmlint/ui-fixtures";
import { createHttpSource, LlmlintDataProvider } from "../src/data/index.ts";
import { RuleHistory } from "../src/history/index.ts";
import { RunList, RunView } from "../src/runs/index.ts";
import type { Fetch } from "../src/shared/http.ts";
import { RunConversation } from "../src/transcript/index.ts";
import { cleanup, happen, press, render, settle, words } from "./render.tsx";
import { answering } from "./server.ts";

const history: FixtureHistory = workshopHistory();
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
  await settle(100);
  expect(words(page)).toContain("0 of 1 failed");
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
  await settle(1_100);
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

test("a conversation of records no turn can be drawn from says so", async () => {
  const [told] = history.conversations[RUN.six] ?? [];
  if (!told) throw new Error("the workshop holds a conversation");
  const page = await render(
    <RunConversation conversation={{ ...told, records: [{ type: "incomplete" }, "text", {}] }} />,
  );
  expect(words(page)).toContain("The conversation’s records cannot be read.");
});
