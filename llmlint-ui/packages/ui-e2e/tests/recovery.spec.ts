// What a person sees when an answer is lost, late or old, over the real page and its real requests.
import {
  caseRun,
  daysAgo,
  expects,
  filePatch,
  RULES,
  RUN,
  repo,
  suite,
  testExample,
  violation,
} from "@llmlint/ui-fixtures";
import type { Page } from "@playwright/test";
import { copied, expect, type Journey, test } from "../support/journey.ts";
import { VIEWS } from "../support/views.ts";

const rows = (page: Page) => page.getByRole("row").filter({ has: page.getByRole("cell") });
const lost = (what: string) => ({
  status: 503,
  headers: { "content-type": "application/json" },
  body: JSON.stringify({ error: { code: "busy", message: what } }),
});
const asks = (journey: Journey, path: string) => journey.server.asked.filter((each) => each.path === path).length;

test("an answer that cannot be used says what is wrong with it, and is asked for again when a person says", async ({
  page,
  journey,
}) => {
  const run = journey.server.history.runs.find((each) => each.id === RUN.six);
  const answered = (status: number, body: string) => ({ status, headers: {}, body });
  const cases = [
    ["hang up", /Could not reach \/api\/run: /],
    [answered(200, "<html>a proxy</html>"), "/api/run answered 200 with no JSON"],
    [answered(502, "{}"), "/api/run answered 502"],
    [lost("the history is being written"), "the history is being written"],
    [
      answered(200, JSON.stringify({ ...run, schema_version: 2 })),
      "a document of version 2, and this page reads version 1",
    ],
    [
      answered(200, JSON.stringify({ ...run, counts: { ...run?.counts, fail: -1 } })),
      "a document of another shape, at counts.fail",
    ],
  ] as const;
  for (const [answer, said] of cases) {
    // Another address first, so that the page is opened afresh each time.
    await page.goto("about:blank");
    journey.server.intercept = ({ path }) => (path.startsWith("/run?") ? answer : undefined);
    await journey.gallery(`view=run&id=${RUN.six}`);
    await expect(page.getByRole("alert")).toContainText(said);
    journey.server.intercept = undefined;
    await page.getByRole("button", { name: "Try again" }).click();
    await expect(page.getByRole("article", { name: "Run" })).toContainText("2 of 4 failed");
  }
});

test("a conversation with damaged records shows those that can be read", async ({ page, journey }) => {
  const [told] = journey.server.history.conversations[RUN.six] ?? [];
  if (!told?.records) throw new Error("the workshop holds a conversation");
  const [first, second] = told.records;
  told.records = [{ ...Object(first), events: [null] }, second];
  await journey.explorer(`/runs/${RUN.six}/conversations/0`);
  await expect(page.getByText("Answer with the JSON the schema asks for")).toBeVisible();
  await expect(page.getByText("Judge the change against each rule.")).toHaveCount(0);
  told.records = [{ ...Object(first), events: [null] }];
  await page.getByRole("button", { name: "Refresh" }).click();
  await expect(page.getByText("The conversation’s records cannot be read.")).toBeVisible();
});

test("a next page that is lost keeps the rows, and is read when asked for again", async ({ page, journey }) => {
  await journey.explorer("/runs");
  await expect(rows(page)).toHaveCount(50);
  journey.server.intercept = ({ path }) => (path.includes("cursor") ? lost("the history is being written") : undefined);
  await page.getByRole("button", { name: "Show more" }).click();
  await expect(page.getByRole("alert")).toContainText("the history is being written");
  await expect(rows(page)).toHaveCount(50);
  journey.server.intercept = undefined;
  await page.getByRole("button", { name: "Show more" }).click();
  await expect(rows(page)).toHaveCount(100);
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("Refresh reads every page shown again, keeps them where one is lost, and shows a list grown shorter", async ({
  page,
  journey,
}) => {
  await journey.explorer("/runs");
  await page.getByRole("button", { name: "Show more" }).click();
  await expect(rows(page)).toHaveCount(100);
  const refresh = page.getByRole("button", { name: "Refresh" });
  journey.server.intercept = ({ path }) => (path.includes("cursor") ? lost("the history is being written") : undefined);
  await refresh.click();
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(rows(page)).toHaveCount(100);
  journey.server.intercept = undefined;
  journey.server.history.runs = journey.server.history.runs.slice(0, 3);
  await refresh.click();
  await expect(rows(page)).toHaveCount(3);
  await expect(page.getByRole("button", { name: "Show more" })).toHaveCount(0);
});

/** What a view may ask and say nothing of where it is lost again, since nothing it shows is then out of date. */
const UNSAID: Record<string, readonly string[]> = {
  // Whether llmlint-test is there: each view of its answers says itself when they are lost.
  "every view": ["/tests"],
  // How many sources there are, which the overview, where they are listed, says it could not read.
  "one run": ["/overview"],
};

/** The words of the view, but for what it says of a lost answer. */
const wordsKept = (page: Page) =>
  page.getByRole("main").evaluate((main) => {
    const copy = main.cloneNode(true);
    if (!(copy instanceof Element)) return "";
    for (const alert of copy.querySelectorAll('[role="alert"]')) alert.remove();
    return copy.textContent;
  });

for (const [name, address] of Object.entries(VIEWS)) {
  test(`${name} keeps what it shows where Refresh loses any answer behind it, says so, and reads it when asked`, async ({
    page,
    journey,
  }) => {
    await journey.explorer(address);
    await expect(page.getByRole("main").getByRole("status")).toHaveCount(0);
    await page.waitForLoadState("networkidle");
    const said = page.getByRole("alert");
    await expect(said).toHaveCount(0);
    const before = await wordsKept(page);
    // Every question the view asked, so that one added to it later is held to this too.
    const routes = new Set(journey.server.asked.map(({ path }) => path.split("?")[0] ?? ""));
    for (const unsaid of [...(UNSAID["every view"] ?? []), ...(UNSAID[name] ?? [])]) routes.delete(unsaid);
    expect(routes.size).toBeGreaterThan(0);
    for (const route of routes) {
      await test.step(route, async () => {
        journey.server.intercept = ({ path }) =>
          path.split("?")[0] === route ? lost("the history is being written") : undefined;
        await page.getByRole("button", { name: "Refresh" }).click();
        await expect(said.first(), route).toContainText(/Could not read .+ again: the history is being written/);
        await expect(page.getByRole("button", { name: "Refresh" })).toBeEnabled();
        expect(await wordsKept(page), route).toBe(before);
        journey.server.intercept = undefined;
        // One press answers every message of the same question.
        await expect(async () => {
          const again = said.getByRole("button", { name: "Try again" });
          if ((await again.count()) > 0) await again.first().click({ timeout: 1_000 });
          await expect(said).toHaveCount(0, { timeout: 300 });
        }).toPass({ timeout: 10_000 });
        expect(await wordsKept(page), route).toBe(before);
      });
    }
  });
}

test("a list read whole stops at a page that is lost, and goes on when asked", async ({ page, journey }) => {
  journey.server.intercept = ({ path }) => (path.includes("cursor") ? lost("the history is being written") : undefined);
  await journey.gallery("view=ruleset");
  await expect(page.getByRole("alert")).toContainText("the history is being written");
  await expect(page.getByRole("article")).toHaveCount(50);
  const asked = journey.server.asked.length;
  await page.waitForTimeout(500);
  expect(journey.server.asked).toHaveLength(asked);
  journey.server.intercept = undefined;
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("article")).toHaveCount(122);
});

for (const [view, address, asking, kept] of [
  ["runs", "/runs", "/overview", "Today 10:12"],
  ["rules", "/rules", "/overview", "links_name_destination"],
  ["a rule's history", `/rules/${encodeURIComponent(RULES.errors.id)}`, "/rules?", "Reason of evaluation 2."],
  ["test cases", "/cases", "/tests/usage", "icon_only_button"],
  ["suite runs", "/cases/suites", "/tests/usage", "acme/storefront"],
] as const) {
  test(`${view} are shown where the repositories to narrow by are lost, which is said and can be asked again`, async ({
    page,
    journey,
  }) => {
    journey.server.intercept = ({ path }) =>
      path.startsWith(asking) ? lost("the history is being written") : undefined;
    await journey.explorer(address);
    const said = page.getByRole("alert");
    await expect(said).toHaveText(/^Could not read the repositories to narrow by: the history is being written/);
    await expect(page.getByText(kept).filter({ visible: true }).first()).toBeVisible();
    journey.server.intercept = undefined;
    await said.getByRole("button", { name: "Try again" }).click();
    await expect(said).toHaveCount(0);
    const repositories = page.getByRole("combobox", { name: "Repository" });
    await repositories.selectOption({ label: "acme/storefront" });
    await expect(repositories).toHaveValue(repo("storefront"));
  });
}

test("a rule's cases are gathered from every page, and one that is lost is asked for again", async ({
  page,
  journey,
}) => {
  const { tests } = journey.server.history;
  if (!tests) throw new Error("the workshop holds tests");
  const cases = Array.from({ length: 60 }, (_, index) =>
    caseRun(`gathered_${index + 1}`, expects(RULES.images, "fail", { said: "fail", why: "No words for it." })),
  );
  tests.suites.unshift(suite("suite-of-many", daysAgo(0.5), repo("storefront"), cases));
  journey.server.intercept = ({ path }) =>
    path.startsWith("/tests/suite?") ? lost("the suite run is being written") : undefined;
  await journey.explorer(`/rules/${encodeURIComponent(RULES.images.id)}`);
  await expect(page.getByRole("alert")).toContainText("Could not read the test cases: the suite run is being written");
  journey.server.intercept = undefined;
  await page.getByRole("button", { name: "Try again" }).click();
  // One leads, and all the others are a press away, those past the first page of 50 among them.
  await page.getByRole("button", { name: "Show the other 59 test cases" }).click();
  await expect(page.getByRole("region", { name: "Test cases" }).getByRole("article")).toHaveCount(60);
});

test("a case whose newest run never reached llmlint shows the diff an older one judged", async ({ page, journey }) => {
  const { tests } = journey.server.history;
  if (!tests) throw new Error("the workshop holds tests");
  const never = caseRun("bare_failure_text", expects(RULES.errors, "fail", { said: null }), {
    status: "errored",
    reason: "the disk was full",
    lint_run: null,
  });
  tests.suites.unshift(suite("suite-cut-short", daysAgo(0.5), repo("storefront"), [never]));
  await journey.explorer(`/cases/case/${encodeURIComponent(repo("storefront"))}/bare_failure_text`);
  await expect(page.getByRole("region", { name: "Newest run" })).toContainText(
    "Ended before llmlint judged it: the disk was full",
  );
  await expect(page.getByRole("region", { name: "Diff", exact: true })).toContainText("Something went wrong");
});

test("a filter keeps the last answer until its own is there, and another rule shows none of it", async ({
  page,
  journey,
}) => {
  await journey.explorer(`/rules/${encodeURIComponent(RULES.errors.id)}`);
  const history = page.getByRole("table", { name: "History, newest first" });
  await expect(history).toContainText("Reason of evaluation 2.");
  let answer = (): void => undefined;
  const held = new Promise<undefined>((done) => {
    answer = () => done(undefined);
  });
  journey.server.intercept = ({ path }) => (path.startsWith("/rule?") ? held : undefined);
  await page.getByRole("combobox", { name: "Outcome" }).selectOption({ label: "Failed" });
  await expect(history).toHaveAttribute("aria-busy", "true");
  await expect(history).toContainText("Reason of evaluation 2.");
  await page.getByRole("link", { name: "Rules", exact: true }).click();
  await page.getByRole("link", { name: "links_name_destination" }).click();
  await expect(page.getByRole("region", { name: "The rule" })).toContainText("Link text says where the link goes.");
  await expect(page.getByText("Reason of evaluation")).toHaveCount(0);
  answer();
  await expect(history).toContainText("Link reason 1.");
});

test("a page returned to shows at once, asks again only once it is old, and drops what nobody waits for", async ({
  page,
  journey,
}) => {
  await journey.explorer("/runs");
  await expect(rows(page)).toHaveCount(50);
  const withdrawn = page.waitForEvent("requestfailed", (request) => request.url().includes("/api/run?"));
  journey.server.intercept = ({ path }) => (path.startsWith("/run?") ? "never" : undefined);
  await page.getByRole("link", { name: "Today 10:12" }).click();
  await expect(page.getByText("Reading the run…")).toBeVisible();
  await page.goBack();
  await expect(rows(page)).toHaveCount(50);
  expect((await withdrawn).failure()?.errorText).toBe("net::ERR_ABORTED");
  expect(asks(journey, "/runs")).toBe(1);

  journey.server.intercept = undefined;
  await page.getByRole("link", { name: "Today 10:12" }).click();
  await expect(page.getByRole("article", { name: "Run" })).toContainText("2 of 4 failed");
  await page.clock.setFixedTime("2026-07-06T15:01:00Z");
  await page.goBack();
  await expect(rows(page)).toHaveCount(50);
  await expect.poll(() => asks(journey, "/runs")).toBe(2);
});

test("odd patches read as what they are: quoted names, a cut end, a long replaced block, a folder of its own", async ({
  page,
  journey,
}) => {
  const block = (word: string) => Array.from({ length: 60 }, (_, index) => `${word}, ${index});`);
  const patch = [
    'diff --git "a/caf\\303\\251.ts" "b/caf\\303\\251.ts"\n--- "a/caf\\303\\251.ts"\n+++ "b/caf\\303\\251.ts"\n@@ -1 +1 @@\n-one();\n+two();\n',
    filePatch("src/block.ts", {
      before: 1,
      after: 1,
      lines: [...block("set(one").map((line) => `-${line}`), ...block("set(two").map((line) => `+${line}`)],
    }),
    filePatch("web/src/a.ts", { before: 1, after: 1, lines: ["+nested();"] }),
    "diff --git a/src/cut.ts b/src/cut.ts\n--- a/src/cut.ts\n+++ b/src/cut.ts\n@@ -1,9 +1,9 @@\n kept();\n+added();\nand then the mail server cut it off\n",
  ].join("");
  const run = journey.server.history.runs.find((each) => each.id === RUN.six);
  if (!run?.diff) throw new Error("the workshop holds this run");
  const files = ["café.ts", "src/block.ts", "web/src/a.ts", "src/cut.ts"].map((path) => ({
    path,
    added: 1,
    removed: 0,
  }));
  run.diff = { ...run.diff, files };
  for (const outcome of run.outcomes) {
    // The judge ran in web/, so it names the file from there.
    if (outcome.outcome === "fail") outcome.violations = [violation("src/a.ts", 1, "Found from its folder.")];
  }
  journey.server.history.diffs[run.id] = { schema_version: 1, run: run.id, diff: run.diff, patch, unavailable: null };
  await journey.explorer(`/runs/${run.id}`);
  await expect(page.getByRole("region", { name: "café.ts" })).toContainText("two();");
  const long = page.getByRole("region", { name: "src/block.ts" });
  await expect(long.getByRole("code").filter({ hasText: "set(two, 59)" }).getByRole("insertion")).toHaveText("two");
  const cut = page.getByRole("region", { name: "src/cut.ts" });
  await expect(cut.getByRole("code")).toHaveText(["  kept();".slice(1), "+added();"]);
  await page.getByRole("link", { name: "src/a.ts:1" }).first().click();
  await expect(page.locator(":focus")).toContainText("nested();");
  await expect(page.getByRole("region", { name: "web/src/a.ts" }).getByRole("note").first()).toContainText(
    "Found from its folder.",
  );
});

test("a range counts a character outside the first plane as one", async ({ page, journey }) => {
  const examples = testExample("rule-examples");
  const [shown] = examples.examples;
  if (!shown?.rule_id) throw new Error("the committed examples hold one");
  const patch = filePatch("src/tea.ts", { before: 1, after: 1, lines: ['+say("🍵🍵 hot tea");'] });
  // From the second cup to the end of "hot": the seventh character to the eleventh.
  const at = [
    { path: "src/tea.ts", start: { line: 1, column: 7 }, end: { line: 1, column: 11 }, side: "after", text: "🍵 hot" },
  ];
  await page.addInitScript((handed) => Object.assign(window, { handed }), {
    ...examples,
    examples: [{ ...shown, patch, at }],
  });
  await journey.gallery(`view=examples&id=${encodeURIComponent(shown.rule_id)}`);
  // An outline is a drawn mark with no role; its note gives the same range in words.
  await expect(page.locator(".llmlint-diff-range")).toHaveText("🍵 hot");
  await expect(page.getByRole("note")).toContainText("Line 1, characters 7–11");
});

test("a source changed in place shows nothing of the one before, late answers included", async ({ page, journey }) => {
  let answer = (): void => undefined;
  const held = new Promise<undefined>((done) => {
    answer = () => done(undefined);
  });
  journey.server.intercept = ({ path }) => (path.startsWith("/first/") ? held : undefined);
  await journey.gallery("view=switch");
  await expect(page.getByText("Reading the runs…")).toBeVisible();
  await page.getByRole("button", { name: "Use the other source" }).click();
  await expect(rows(page)).toHaveCount(50);
  answer();
  await page.waitForLoadState("networkidle");
  await expect(rows(page)).toHaveCount(50);
  await expect(page.getByRole("alert")).toHaveCount(0);
  // Back to the first, whose routes this server has not: while it is asked and once it has refused,
  // none of the other's rows are shown.
  let refuse = (): void => undefined;
  const asked = new Promise<undefined>((done) => {
    refuse = () => done(undefined);
  });
  journey.server.intercept = ({ path }) => (path.startsWith("/first/") ? asked : undefined);
  await page.getByRole("button", { name: "Use the other source" }).click();
  await expect(page.getByText("Reading the runs…")).toBeVisible();
  await expect(rows(page)).toHaveCount(0);
  refuse();
  await expect(page.getByRole("alert")).toContainText("there is no route /first/runs");
  await expect(rows(page)).toHaveCount(0);
});

test("a place on the side before a change is marked there, and part of a line copies as that part", async ({
  page,
  journey,
}) => {
  const examples = testExample("rule-examples");
  const [, , declined] = examples.examples;
  if (!declined?.rule_id) throw new Error("the committed examples hold one of a removed line");
  await page.addInitScript((handed) => Object.assign(window, { handed }), examples);
  await journey.gallery(`view=examples&id=${encodeURIComponent(declined.rule_id)}`);
  const failing = page.getByRole("figure").filter({ hasText: "Fails" });
  await expect(failing.getByRole("note")).toContainText("Line 15, characters 5–65, before the change");
  const removed = failing.getByRole("code").filter({ hasText: "Try another card" });
  await expect(failing.getByText("Line 15, removed.", { exact: false })).toBeAttached();
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await removed.getByText("Error", { exact: true }).dblclick();
  await page.keyboard.press("ControlOrMeta+c");
  expect((await page.evaluate(() => navigator.clipboard.readText())).trim()).toBe("Error");
  expect(await copied(page, removed)).toContain('throw new Error("Your card was declined. Try another card.");');
});
