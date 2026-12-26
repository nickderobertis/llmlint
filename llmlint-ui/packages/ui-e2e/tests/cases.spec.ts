import { type FixtureHistory, LONG_PATH, RULES, workshopHistory } from "@llmlint/ui-fixtures";
import type { Locator, Page } from "@playwright/test";
import { expect, type Journey, overflowing, test } from "../support/journey.ts";

const casePage = (name: string) => `/cases/case/${encodeURIComponent("github.example.com/acme/storefront")}/${name}`;
const rowsOf = (page: Page, name: string): Locator =>
  page
    .getByRole("table", { name })
    .getByRole("row")
    .filter({ has: page.getByRole("cell") });

// An outline is a drawn mark hidden from assistive technology, which is told of the place by the note under it; only its class names it
const outlineOn = (line: Locator) => line.locator("..").locator(".llmlint-diff-outline");
const rangesOn = (line: Locator) => line.locator(".llmlint-diff-range");

test("the cases not as expected come first, and one opens to everything its document has", async ({
  page,
  journey,
}) => {
  await journey.explorer("/cases");
  const rows = rowsOf(page, "Test cases, those not as expected first");
  await expect(rows.first()).toContainText("Not as expected");
  const results = await rows.allInnerTexts();
  const lastWrong = results.findLastIndex((text) => text.includes("Not as expected"));
  expect(results.slice(0, lastWrong + 1).every((text) => text.includes("Not as expected"))).toBe(true);
  expect(lastWrong).toBe(3);
  await expect(rows.filter({ hasText: "icon_only_button" })).toContainText("from acme/shared-rules v2.1.0");
  await expect(rows.filter({ hasText: "price_with_code" })).not.toContainText("from acme");

  await page.getByRole("link", { name: "icon_only_button" }).click();
  const [newest] = workshopHistory().tests?.suites ?? [];
  const document = newest?.cases.find((each) => each.name === "icon_only_button");
  await expect(page.getByRole("link", { name: `Commit ${document?.commit.slice(0, 7)}` }).first()).toHaveAttribute(
    "href",
    document?.url ?? "",
  );
  await expect(page.getByRole("list", { name: "Rules" })).toContainText("buttons_have_labels");
  await expect(page.getByRole("list", { name: "Rules" })).toContainText("plugin v2.1.0");
  await expect(page.getByRole("list", { name: "Rules" }).getByRole("link", { name: /definition/ })).toHaveAttribute(
    "href",
    RULES.buttons.url ?? "",
  );
  const said = page.getByRole("region", { name: "Newest run" });
  await expect(said).toContainText("Expected fail, at line 13; said pass, so it named no line");
  await expect(said).toContainText("The bin icon makes the button’s purpose clear.");
  await expect(rowsOf(page, "Runs of this case, newest first")).toHaveCount(2);
});

test("a wrong pass marks where the case says and where an earlier run pointed, apart", async ({ page, journey }) => {
  await journey.explorer(casePage("icon_only_button"));
  const diff = page.getByRole("region", { name: "Diff", exact: true });
  await expect(diff.getByRole("note")).toHaveText([
    /The case says the rule fails here.*A bin icon alone gives the button no name\./,
    /llmlint pointed here on Jun 21, in an earlier run.*“Save for later” does not say which item\./,
  ]);
  const expected = outlineOn(diff.getByRole("code").filter({ hasText: "<BinIcon/>" }));
  const earlier = outlineOn(diff.getByRole("code").filter({ hasText: "Save for later" }));
  await expect(expected).toHaveCSS("border-left-style", "solid");
  await expect(earlier).toHaveCSS("border-left-style", "dashed");
});

/** The workshop with 45 more wrong passes of `icon_only_button` between its newest run and the one that
 * named a line, so that one is on the third page. Only that one reached llmlint, unless `newestRan`. */
const buried =
  (newestRan: boolean) =>
  (history: FixtureHistory): FixtureHistory => {
    const { tests } = history;
    const [newest, ...older] = tests?.suites ?? [];
    const wrong = newest?.cases.find((each) => each.name === "icon_only_button");
    if (!tests || !newest || !wrong) throw new Error("the workshop holds a wrong pass");
    if (!newestRan) wrong.lint_run = null;
    const between = Array.from({ length: 45 }, (_, index) => ({
      ...newest,
      id: `suite-between-${index}`,
      started: new Date(Date.parse(newest.started) - (index + 1) * 3_600_000).toISOString(),
      cases: [{ ...wrong, lint_run: null }],
    }));
    return { ...history, tests: { ...tests, suites: [newest, ...between, ...older] } };
  };

/** Refuses a case's runs over every date: their first page, or those after it. */
const losing =
  (which: "first" | "later"): Journey["server"]["intercept"] =>
  ({ path }) =>
    path.startsWith("/tests/case?") && path.includes("since=1970") && path.includes("cursor") === (which === "later")
      ? {
          status: 503,
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ error: { code: "busy", message: "the history is being written" } }),
        }
      : undefined;

test.describe("where the run that named a line is pages back", () => {
  const POINTED = /llmlint pointed here on Jun 21, in an earlier run/;

  test.describe("and alone reached llmlint", () => {
    test.use({ change: { to: buried(false) } });
    test("a case shows its diff and its line, and lists the newest runs still", async ({ page, journey }) => {
      await journey.explorer(casePage("icon_only_button"));
      const diff = page.getByRole("region", { name: "Diff", exact: true });
      await expect(diff.getByRole("note").filter({ hasText: POINTED })).toBeVisible();
      await expect(rowsOf(page, "Runs of this case, newest first").first()).toBeVisible();
      expect(await rowsOf(page, "Runs of this case, newest first").count()).toBeLessThan(47);
    });
  });

  test.describe("behind a newest that ran", () => {
    test.use({ change: { to: buried(true) } });
    test("a rule's page marks its line in the case", async ({ page, journey }) => {
      await journey.explorer(`/rules/${encodeURIComponent(RULES.buttons.id)}`);
      const card = page.getByRole("article", { name: "Test case icon_only_button" });
      await expect(card.getByRole("note").filter({ hasText: POINTED })).toBeVisible();
    });

    test("a case whose runs over every date are lost says so beside what it has, and reads them when asked", async ({
      page,
      journey,
    }) => {
      const diff = page.getByRole("region", { name: "Diff", exact: true });
      const lost = page.getByRole("alert");
      const again = page.getByRole("button", { name: "Try again" });
      // One for each run; one that never reached llmlint has a second row saying so.
      const runs = rowsOf(page, "Runs of this case, newest first").getByRole("link", { name: "Suite run" });

      journey.server.intercept = losing("first");
      await journey.explorer(casePage("icon_only_button"));
      await expect(lost).toContainText("Could not read this case’s newest run: the history is being written");
      await expect(runs).toHaveCount(20);
      await expect(page.getByRole("region", { name: "Newest run" })).toHaveCount(0);

      // Its newest run is then there, and the page after it is the one lost.
      journey.server.intercept = losing("later");
      await again.click();
      await expect(lost).toContainText("Could not read this case’s earlier runs: the history is being written");
      await expect(page.getByRole("region", { name: "Newest run" })).toContainText("said pass, so it named no line");
      await expect(diff.getByRole("note")).toHaveText([/The case says the rule fails here/]);

      // Listed over every date, the runs shown and the runs behind the marks are one question.
      await page.getByRole("combobox", { name: "Dates" }).selectOption({ label: "All dates" });
      await expect(lost).toHaveCount(1);
      await expect(lost).toContainText("Could not read the test case again: the history is being written");
      await expect(runs).toHaveCount(20);

      journey.server.intercept = undefined;
      await again.click();
      await expect(diff.getByRole("note").filter({ hasText: POINTED })).toBeVisible();
      await expect(lost).toHaveCount(0);
    });

    for (const [which, title] of [
      ["first", "a rule's case whose history is lost"],
      ["later", "a rule's case whose history is lost pages back"],
    ] as const) {
      test(`${title} says so in its card, and is marked once it is read`, async ({ page, journey }) => {
        journey.server.intercept = losing(which);
        await journey.explorer(`/rules/${encodeURIComponent(RULES.buttons.id)}`);
        const card = page.getByRole("article", { name: "Test case icon_only_button" });
        await expect(card.getByRole("alert")).toContainText(
          "Could not read this case’s earlier runs: the history is being written",
        );
        await expect(card.getByRole("note")).toHaveText([/The case says the rule fails here/]);
        await expect(card).toContainText("said pass, so it named no line");
        journey.server.intercept = undefined;
        await card.getByRole("button", { name: "Try again" }).click();
        await expect(card.getByRole("note").filter({ hasText: POINTED })).toBeVisible();
        await expect(card.getByRole("alert")).toHaveCount(0);
      });
    }
  });
});

test("a range within one line is outlined round its characters alone, its changed words still marked", async ({
  page,
  journey,
}) => {
  await journey.explorer(casePage("names_the_way_on"));
  const diff = page.getByRole("region", { name: "Diff", exact: true });
  const line = diff.getByRole("code").filter({ hasText: "Try another card" });
  await expect(rangesOn(line)).toHaveText("Card declined. Try another card.");
  await expect(rangesOn(line)).toHaveCSS("outline-style", "solid");
  await expect(rangesOn(line).getByRole("insertion")).toHaveText(" Try another card.");
  await expect(rangesOn(line).getByRole("insertion")).toHaveCSS("text-decoration-line", "underline");
  await expect(diff.getByRole("note").filter({ hasText: "The case says" })).toContainText("Line 19, characters 9–40");
});

for (const width of [1440, 390]) {
  test(`a range over two lines and a path of 200 characters show whole at ${width} px`, async ({ page, journey }) => {
    await page.setViewportSize({ width, height: 900 });
    await journey.explorer(casePage("advice_over_lines"));
    const diff = page.getByRole("region", { name: "Diff", exact: true });
    const lines = diff.getByRole("code");
    await expect(rangesOn(lines.filter({ hasText: "Your card was declined" }))).toHaveText(
      '"Your card was declined.",',
    );
    await expect(rangesOn(lines.filter({ hasText: "Try another card" }))).toHaveText('"Try another card."');
    await expect(diff.getByRole("note").first()).toContainText("Line 5, character 5 to line 6, character 23");
    expect(LONG_PATH).toHaveLength(200);
    await expect(page.getByRole("region", { name: "Newest run" }).getByText(LONG_PATH, { exact: true })).toBeVisible();
    expect(await overflowing(page, page.getByRole("main"))).toEqual([]);
  });
}

test("a fail is at its line, a pass about it, and one about something else names no line", async ({
  page,
  journey,
}) => {
  const words = {
    bare_failure_text: "Expected fail, at line 30; said fail, at line 30",
    names_the_way_on: "Expected pass, about line 19; said pass, about line 19",
    passes_for_another_reason: "Expected pass, about line 15; said pass, about something else",
  };
  for (const [name, text] of Object.entries(words)) {
    await journey.explorer(casePage(name));
    await expect(page.getByRole("region", { name: "Newest run" }).getByText(text, { exact: true })).toBeVisible();
  }
});

test("a recorded run opens the lint run behind it and its conversation, and leads back to its suite run", async ({
  page,
  journey,
}) => {
  await journey.explorer(casePage("bare_failure_text"));
  const runs = rowsOf(page, "Runs of this case, newest first");
  await runs.getByRole("link", { name: "Lint run of bare_failure_text" }).click();
  const run = page.getByRole("article", { name: "Run" });
  await expect(run.getByRole("region", { name: "Result" })).toContainText("1 of 2 failed");
  await expect(run.getByRole("region", { name: "Diff", exact: true })).toContainText("Something went wrong");
  await page.goBack();
  await runs.getByRole("link", { name: "Conversation" }).click();
  await expect(page.getByText("README.md still says 20 lines, so the rule does not hold.")).toBeVisible();
  await page.goBack();
  await runs.getByRole("link", { name: "Suite run" }).click();
  await expect(page.getByRole("article", { name: "Suite run" })).toContainText("4 of 8 cases as expected");
});

test("a product that draws no conversations links to none, and an address of one opens its lint run", async ({
  page,
  journey,
}) => {
  await journey.explorer(casePage("bare_failure_text"), "no-conversations");
  const runs = rowsOf(page, "Runs of this case, newest first");
  await expect(page.getByRole("link", { name: /Conversation/ })).toHaveCount(0);
  await runs.getByRole("link", { name: "Lint run of bare_failure_text" }).click();
  const run = page.getByRole("article", { name: "Run" });
  await expect(run.getByRole("region", { name: "Result" })).toContainText("1 of 2 failed");
  await expect(page.getByRole("link", { name: /Conversation/ })).toHaveCount(0);
  const { hash } = new URL(page.url());
  // Another product's link to the first conversation of the same lint run.
  await journey.explorer(`${hash.slice(1).split("?")[0]}/0`, "no-conversations");
  await expect(run.getByRole("region", { name: "Result" })).toContainText("1 of 2 failed");
  await expect(page.getByText("README.md still says 20 lines")).toHaveCount(0);
});
