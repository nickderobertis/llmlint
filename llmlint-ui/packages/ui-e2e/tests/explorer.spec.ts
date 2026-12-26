import { type FixtureHistory, RULES, RUN } from "@llmlint/ui-fixtures";
import type { Page } from "@playwright/test";
import { expect, test } from "../support/journey.ts";

const rule = `/rules/${encodeURIComponent(RULES.errors.id)}`;
const tabs = (page: Page) => page.getByRole("navigation", { name: "llmlint" }).getByRole("link");
/** Every address of the explorer's own the page links to. */
const addresses = (page: Page) =>
  page
    .getByRole("link")
    .evaluateAll((links) =>
      links.map((link) => link.getAttribute("href") ?? "").filter((href) => href.startsWith("#")),
    );

test("all five views are offered by default, and given some, those alone", async ({ page, journey }) => {
  await journey.explorer();
  await expect(tabs(page)).toHaveText(["Overview", "Rules", "Runs", "Test cases", "Storage"]);

  await journey.explorer("", "views=rules,overview");
  await expect(tabs(page)).toHaveText(["Overview", "Rules"]);
  await expect(page.getByRole("region", { name: "Latest runs" })).toContainText("Today 10:12");
  for (const address of ["", "/rules", rule]) {
    await journey.explorer(address, "views=rules,overview");
    await expect(page.getByRole("table").first()).toBeVisible();
    expect((await addresses(page)).filter((href) => !/^#\/(overview|rules)/.test(href))).toEqual([]);
  }
  for (const address of [`/runs/${RUN.six}`, "/cases", "/storage", "/no-such-view"]) {
    await journey.explorer(address, "views=rules,overview");
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Overview");
    await journey.explorer(address, "views=storage,rules");
    if (address !== "/storage") await expect(page.getByRole("heading", { level: 1 })).toHaveText("Rules");
  }
});

test("an empty list of views is refused, and so is the test cases' alone without their part", async ({
  page,
  journey,
}) => {
  await journey.explorer("", "views=");
  await expect(page.getByRole("alert")).toContainText("needs at least one view");
  await journey.explorer("", "views=cases&no-tests");
  await expect(page.getByRole("alert")).toContainText("offers `cases` only with `tests`");
});

test("a product may keep the explorer's address in a place of its own", async ({ page, journey }) => {
  await journey.explorer("", "own-address&at=/runs");
  await page.getByRole("link", { name: "Today 10:12" }).click();
  await expect(page).toHaveURL(new RegExp(`at=%2Fruns%2F${RUN.six}$`));
  await expect(page.getByRole("article", { name: "Run" })).toContainText("2 of 4 failed");
  await page.goBack();
  await expect(page.getByRole("table", { name: "Runs, newest first" })).toBeVisible();
});

test("Refresh asks again for what is on screen, and an idle page asks nothing", async ({ page, journey }) => {
  await journey.explorer("/runs");
  await expect(page.getByRole("table").getByRole("row")).toHaveCount(51);
  const asked = journey.server.asked.length;
  const [newest] = journey.server.history.runs;
  if (!newest) throw new Error("the workshop holds runs");
  journey.server.history.runs.unshift({ ...newest, id: "run-just-now", timestamp: "2026-07-06T14:59:00Z" });
  await page.waitForTimeout(1_000);
  expect(journey.server.asked).toHaveLength(asked);
  await page.getByRole("button", { name: "Refresh" }).click();
  await expect(page.getByRole("link", { name: "Today 14:59" })).toBeVisible();
});

const PAGES = ["", "/rules", rule, "/runs", `/runs/${RUN.six}`, "/storage"];

for (const [name, query, change] of [
  ["left out", "no-tests", (tests: FixtureHistory["tests"]) => tests],
  ["not installed", "", (): FixtureHistory["tests"] => undefined],
] as const) {
  test.describe(`with llmlint-test ${name}`, () => {
    test.use({
      change: { to: (history) => ({ ...history, tests: change(history.tests) }) },
    });
    test("no view shows a sign of it, and nothing is asked beyond whether it is there", async ({ page, journey }) => {
      for (const address of PAGES) {
        await journey.explorer(address, query);
        await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
        await expect(page.getByRole("main").getByRole("status")).toHaveCount(0);
        await expect(tabs(page)).toHaveText(["Overview", "Rules", "Runs", "Storage"]);
        // No word anywhere in the page is what is asserted, so the page is read whole
        expect(await page.locator("body").innerText()).not.toMatch(/\btest case|\btest run|\bsuite|llmlint-test/i);
        await expect(page.getByRole("region", { name: "Test cases" })).toHaveCount(0);
        expect((await addresses(page)).filter((href) => href.startsWith("#/cases"))).toEqual([]);
      }
      await journey.explorer("/cases", query);
      await expect(page.getByRole("heading", { level: 1 })).toHaveText("Overview");
      const asked = journey.server.asked.map(({ path }) => path).filter((path) => path.startsWith("/tests"));
      expect([...new Set(asked)]).toEqual(query ? [] : ["/tests"]);
    });
  });
}

test.describe("with an llmlint-test this page cannot read", () => {
  test.use({
    change: {
      to: (history) => ({
        ...history,
        tests: history.tests && { ...history.tests, state: "unreadable" as const, version: "9.1.0", needs: "0.3.0" },
      }),
    },
  });
  test("the Test cases view alone names its version", async ({ page, journey }) => {
    for (const address of PAGES) {
      await journey.explorer(address);
      await expect(page.getByRole("main").getByRole("status")).toHaveCount(0);
      await expect(page.getByRole("main")).not.toContainText("9.1.0");
      await expect(page.getByRole("region", { name: "Test cases" })).toHaveCount(0);
    }
    await tabs(page).filter({ hasText: "Test cases" }).click();
    await expect(
      page.getByText("llmlint-test 9.1.0 is installed, and this page cannot read its documents."),
    ).toHaveCount(1);
  });
});

test("an llmlint-test that could not be asked about shows no sign until Refresh finds it", async ({
  page,
  journey,
}) => {
  journey.server.intercept = ({ path }) => (path === "/tests" ? "hang up" : undefined);
  await journey.explorer("/runs");
  await expect(page.getByRole("table")).toBeVisible();
  await expect(tabs(page)).toHaveText(["Overview", "Rules", "Runs", "Storage"]);
  await expect(page.getByRole("alert")).toHaveCount(0);
  journey.server.intercept = undefined;
  await page.getByRole("button", { name: "Refresh" }).click();
  await expect(tabs(page)).toHaveText(["Overview", "Rules", "Runs", "Test cases", "Storage"]);
});

test("with an llmlint-test that never answers, every page of llmlint's is whole and can be used", async ({
  page,
  journey,
}) => {
  journey.server.intercept = ({ path }) => (path.startsWith("/tests") ? "never" : undefined);
  await journey.explorer();
  await expect(page.getByRole("table", { name: "Repositories" }).getByRole("row")).toHaveCount(4);
  await tabs(page).filter({ hasText: "Storage" }).click();
  await page.getByRole("button", { name: "Remove old runs" }).click();
  await expect(page.getByRole("dialog")).toContainText(/Remove \d+ of llmlint’s runs\?/);
  await page.keyboard.press("Escape");
  await journey.explorer(rule);
  await expect(page.getByRole("table", { name: "History, newest first" })).toBeVisible();
  await page.getByRole("combobox", { name: "Outcome" }).selectOption({ label: "Failed" });
  await expect(page.getByRole("table").getByRole("row")).toHaveCount(5);
});

for (const width of [1440, 390]) {
  test(`a rule's cases stand in the room held for them at ${width} px, and nothing below moves`, async ({
    page,
    journey,
  }) => {
    await page.setViewportSize({ width, height: 900 });
    let answer = (): void => undefined;
    const held = new Promise<undefined>((done) => {
      answer = () => done(undefined);
    });
    // The server says llmlint-test is there, and holds its cases until told.
    journey.server.intercept = ({ path }) => (path.startsWith("/tests/cases") ? held : undefined);
    await journey.explorer(rule);
    const history = page.getByRole("table", { name: "History, newest first" });
    await expect(history).toBeVisible();
    await expect(page.getByText("Reading the test cases…")).toBeVisible();
    const before = await history.boundingBox();
    answer();
    const cases = page.getByRole("region", { name: "Test cases" });
    await expect(cases.getByRole("article")).toHaveCount(2);
    await expect(cases.getByRole("article").first()).toContainText("Try another card");
    await expect(cases.getByRole("button", { name: "Show the other 2 test cases" })).toBeVisible();
    expect((await history.boundingBox())?.y).toBe(before?.y);
    await expect(cases).not.toContainText("icon_only_button");
  });
}

test("a case opened to its whole diff has all the room it needs, and gives it back", async ({ page, journey }) => {
  await journey.explorer(rule);
  const cases = page.getByRole("region", { name: "Test cases" });
  const failing = cases.getByRole("article", { name: "Test case bare_failure_text" });
  await expect(failing).toContainText("Something went wrong");
  const height = async () => (await failing.boundingBox())?.height;
  const held = await height();
  await failing.getByRole("button", { name: "Whole diff" }).click();
  const fits = () => failing.evaluate((card) => card.scrollHeight <= card.clientHeight);
  await expect.poll(fits).toBe(true);
  await failing.getByRole("button", { name: "Show less" }).click();
  await expect.poll(height).toBe(held);
});

test("a rule with no case says so in one line", async ({ page, journey }) => {
  await journey.explorer(`/rules/${encodeURIComponent(RULES.links.id)}`);
  await expect(page.getByText("No test case expects anything of this rule")).toBeVisible();
});

test("a page opened from far down another starts at its top", async ({ page, journey }) => {
  await page.setViewportSize({ width: 1440, height: 400 });
  const name = page.getByRole("heading", { name: "links_name_destination" });
  const history = page.getByRole("table", { name: "History, newest first" });
  const link = page.getByRole("link", { name: "links_name_destination" }).first();
  // Read once before, so it is as tall as the list at once and nothing else brings its top back.
  await journey.explorer(`/rules/${encodeURIComponent(RULES.links.id)}`);
  await expect(history).toBeVisible();
  await tabs(page).filter({ hasText: "Rules" }).click();
  await expect(link).toBeVisible();
  await page.evaluate(() => window.scrollTo(0, document.documentElement.scrollHeight));
  expect(await page.evaluate(() => window.scrollY)).toBeGreaterThan(200);
  // Followed where it stands: a pointer would first scroll back up to it.
  await link.evaluate((to: HTMLElement) => to.click());
  await expect(history).toBeVisible();
  await expect(name).toBeInViewport({ ratio: 1 });
});
