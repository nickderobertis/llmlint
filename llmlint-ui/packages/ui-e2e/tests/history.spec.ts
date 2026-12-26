import { ALTERNATING, daysAgo, PAGED, RULES, repo } from "@llmlint/ui-fixtures";
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "../support/journey.ts";

const rulePage = (id: string) => `/rules/${encodeURIComponent(id)}`;
const rowsOf = (page: Page, name = "History, newest first"): Locator =>
  page
    .getByRole("table", { name })
    .getByRole("row")
    .filter({ has: page.getByRole("cell") });

/** Shows every page of a list. */
async function readAll(page: Page, rows: Locator): Promise<void> {
  const more = page.getByRole("button", { name: "Show more" });
  while (await more.isVisible()) {
    const before = await rows.count();
    await more.click();
    await expect.poll(() => rows.count()).toBeGreaterThan(before);
  }
}

test("a history gives each evaluation in order, with its wording, and Changed where a repository's changed", async ({
  page,
  journey,
}) => {
  await journey.explorer(rulePage(RULES.errors.id));
  const rows = rowsOf(page);
  // The run with every outcome judged this rule too, after the ones below.
  await expect(rows).toHaveCount(ALTERNATING.length + 1);
  const [first, ...rest] = await rows.all();
  await expect(first as Locator).toContainText("“Payment failed” does not say what the shopper can do next.");
  for (const [index, row] of rest.entries()) {
    const { repository, result, old } = ALTERNATING[index] as (typeof ALTERNATING)[number];
    await expect(row).toContainText(repository.replace(/^[^/]+\//, ""));
    await expect(row).toContainText(result === "fail" ? "Failed" : "Passed");
    await expect(row).toContainText(`Reason of evaluation ${index + 1}.`);
    await expect(row.getByRole("link", { name: /^Commit [0-9a-f]{7}$/ })).toHaveAttribute("href", /^https:/);
    await expect(row).toContainText("1 file, +1 −1");
    await expect(row.getByRole("button")).toHaveText(old ? "Jul 1" : "Jul 4");
  }
  // Billing and the storefront each moved to the new wording once; the docs never did.
  await expect(rows.filter({ hasText: "Changed" })).toHaveText([
    /Reason of evaluation 2\./,
    /Reason of evaluation 5\./,
  ]);
  const oldest = rest.at(-1) as Locator;
  await oldest.getByRole("button", { name: "Wording of Jul 1" }).click();
  await expect(page.getByRole("blockquote")).toHaveText("An error says what went wrong.");
});

test("a history narrows by repository and by outcome", async ({ page, journey }) => {
  await journey.explorer(rulePage(RULES.errors.id));
  const rows = rowsOf(page);
  await page.getByRole("combobox", { name: "Repository" }).selectOption({ label: "acme/billing" });
  await expect(rows).toHaveCount(ALTERNATING.filter((each) => each.repository === repo("billing")).length);
  await page.getByRole("combobox", { name: "Outcome" }).selectOption({ label: "Failed" });
  await expect(rows).toHaveCount(1);
  await expect(rows).toContainText("Reason of evaluation 8.");
  await expect(page.getByText("1 of 1 failed")).toBeVisible();
});

test("real evaluations and tests' never stand together", async ({ page, journey }) => {
  await journey.explorer(rulePage(RULES.errors.id));
  await expect(rowsOf(page)).toHaveCount(ALTERNATING.length + 1);
  await expect(page.getByRole("table")).not.toContainText("names_the_way_on");
  await page.getByRole("checkbox", { name: "Test runs" }).check();
  const tests = rowsOf(page, "Test runs of this rule, newest first");
  await expect(tests).toHaveCount(4);
  await expect(tests.filter({ hasText: "names_the_way_on" })).toContainText("It names the cause and what to try.");
  await expect(rowsOf(page)).toHaveCount(0);
  await expect(page.getByText("2 of 4 failed")).toBeVisible();
  await page.getByRole("checkbox", { name: "Test runs" }).uncheck();
  await expect(rowsOf(page)).toHaveCount(ALTERNATING.length + 1);
});

test("one passing and one failing case stand above the history, the rest behind a link", async ({ page, journey }) => {
  await journey.explorer(rulePage(RULES.errors.id));
  const cases = page.getByRole("region", { name: "Test cases" }).getByRole("article");
  // Of each kind the one with both a place and a reason; the others say less.
  await expect(cases).toHaveCount(2);
  await expect(cases.nth(0)).toContainText("names_the_way_on");
  await expect(cases.nth(0)).toContainText("Expected pass, about line 19; said pass, about line 19");
  await expect(cases.nth(1)).toContainText("bare_failure_text");
  await expect(cases.nth(1)).toContainText("Expected fail, at line 30; said fail, at line 30");
  await page.getByRole("button", { name: "Show the other 2 test cases" }).click();
  await expect(cases).toHaveCount(4);
  await expect(page.getByRole("region", { name: "Test cases" })).toContainText("advice_over_lines");
  await expect(page.getByRole("region", { name: "Test cases" })).toContainText("refusal_without_places");
});

test("a person reaches every evaluation, past the first page and past 90 days", async ({ page, journey }) => {
  await journey.explorer(rulePage(RULES.links.id));
  const rows = rowsOf(page);
  await expect(rows).toHaveCount(100);
  const strip = page.getByRole("img", { name: /^Latest \d+ of / });
  const shown = await strip.getAttribute("aria-label");
  await page.getByRole("combobox", { name: "Dates" }).selectOption({ label: "All dates" });
  // One more run, the one with every outcome, judged it as not relevant.
  await expect(page.getByText(`100 of ${PAGED.total + 1} evaluations shown`)).toBeVisible();
  await readAll(page, rows);
  await expect(rows).toHaveCount(PAGED.total + 1);
  const texts = await rows.allInnerTexts();
  for (let index = 0; index < PAGED.total; index += 1) {
    const text = texts[index + 1] ?? "";
    const day = new Date(daysAgo(PAGED.days(index)));
    expect(text).toContain(day.toLocaleDateString("en-US", { month: "short", day: "numeric", timeZone: "UTC" }));
    expect(text).toContain(index % 2 === 0 ? "acme/docs" : "acme/billing");
    expect(text).toContain("6 files, +6 −6");
    expect(text).toContain(index % 5 === 0 ? "Failed" : "Passed");
    expect(text).toContain(`Link reason ${index + 1}.`);
  }
  expect(shown).toMatch(/^Latest \d+ of 116:/);
  await expect(strip).toHaveAttribute("aria-label", /^Latest \d+ of 261:/);
});

test.describe("a rule judged 5,000 times", () => {
  test.use({ history: "busy" });
  for (const [name, width, most] of [
    ["desktop", 1440, 115],
    ["phone", 390, 35],
  ] as const) {
    test(`its strip stays on one line at ${name} width and says how many it shows of all it counts`, async ({
      page,
      journey,
    }) => {
      await page.setViewportSize({ width, height: 900 });
      await journey.explorer(rulePage(RULES.errors.id));
      const strip = page.getByRole("img", { name: /^Latest \d+ of 5,000/ });
      await expect(strip).toBeVisible();
      const [, shown] = /^Latest (\d+)/.exec((await strip.getAttribute("aria-label")) ?? "") ?? [];
      expect(Number(shown)).toBeGreaterThan(20);
      expect(Number(shown)).toBeLessThan(most);
      await expect(page.getByText(`Latest ${shown} of 5,000`, { exact: true })).toBeVisible();
      const box = await strip.boundingBox();
      expect(box?.height).toBe(22);
      expect((box?.x ?? 0) + (box?.width ?? 0)).toBeLessThanOrEqual(width);
      await expect(page.getByText("5,000 evaluations", { exact: true })).toBeVisible();
      const counts = await page.getByRole("list", { name: "Outcomes" }).getByRole("listitem").allInnerTexts();
      const sum = counts.reduce((total, text) => total + Number(/[\d,]+/.exec(text)?.[0].replace(",", "")), 0);
      expect(sum).toBe(5_000);
    });
  }
});
