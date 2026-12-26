import { workshopHistory } from "@llmlint/ui-fixtures";
import { expect, test } from "../support/journey.ts";

const SUITES = "/cases/suites";
const CASES = "Cases of this suite run, those not as expected first";

test("suite runs list newest first, and one opens to its own cases, the wrong ones first", async ({
  page,
  journey,
}) => {
  await journey.explorer(SUITES);
  const list = page.getByRole("list", { name: "Suite runs, newest first" }).getByRole("listitem");
  const within = (workshopHistory().tests?.suites ?? []).filter(
    (suite) => Date.parse(suite.started) > Date.parse("2026-04-07T15:00:00Z"),
  );
  const newestFirst = within.sort((a, b) => Date.parse(b.started) - Date.parse(a.started));
  await expect(list).toHaveCount(newestFirst.length);
  for (const [index, suite] of newestFirst.entries()) {
    await expect(list.nth(index)).toContainText(suite.repository?.replace(/^[^/]+\//, "") ?? "");
    await expect(list.nth(index)).toContainText(`${suite.passed_count} of ${suite.case_count} as expected`);
  }
  await expect(list.first()).toContainText("Yesterday 15:00");
  await list.first().getByRole("link").click();
  const suite = page.getByRole("article", { name: "Suite run" });
  await expect(suite).toContainText("2 min 14 s");
  await expect(suite).toContainText("llmlint-test 0.3.0");
  const names = await suite
    .getByRole("table", { name: CASES })
    .getByRole("link", { name: /^[a-z_]+$/ })
    .allInnerTexts();
  const cases = names.filter((name) => newestFirst[0]?.cases.some((each) => each.name === name));
  expect([...cases].sort()).toEqual(newestFirst[0]?.cases.map((each) => each.name).sort());
  const wrong = newestFirst[0]?.cases.filter((each) => !each.passed).map((each) => each.name) ?? [];
  expect(cases.slice(0, wrong.length)).toEqual(wrong);
  await suite.getByRole("link", { name: "Lint run of icon_only_button" }).click();
  await expect(page.getByRole("article", { name: "Run" })).toBeVisible();
});

test("a case with no lint run says so and why, there and on its own page, and links to none", async ({
  page,
  journey,
}) => {
  await journey.explorer(`${SUITES}/suite-newest`);
  const table = page.getByRole("table", { name: CASES });
  await expect(table.getByRole("row").filter({ hasText: "price_with_code" })).toContainText("No lint run");
  const reason = "Ended before llmlint judged it: its commit could not be found";
  await expect(table.getByText(reason)).toBeVisible();
  await expect(table.getByRole("link", { name: "Lint run of price_with_code" })).toHaveCount(0);
  await expect(table.getByText("the reason’s judge gave no answer")).toBeVisible();
  await table.getByRole("link", { name: "price_with_code" }).click();
  await expect(page.getByRole("region", { name: "Newest run" })).toContainText(reason);
  await expect(page.getByRole("region", { name: "Runs of this case" })).toContainText(reason);
  await expect(page.getByRole("link", { name: /Lint run/ })).toHaveCount(0);
  await journey.explorer(SUITES.replace("suites", "case/github.example.com%2Facme%2Fstorefront/reader_gave_up"));
  await expect(page.getByRole("region", { name: "Newest run" })).toContainText("the reason’s judge gave no answer");
});

test("in a narrow width a person opens a suite run from the list and returns to it", async ({ page, journey }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await journey.explorer(SUITES);
  const list = page.getByRole("list", { name: "Suite runs, newest first" });
  await expect(page.getByRole("article", { name: "Suite run" })).toHaveCount(0);
  await list.getByRole("link").first().click();
  await expect(page.getByRole("article", { name: "Suite run" })).toBeVisible();
  await expect(list).toHaveCount(0);
  await page.getByRole("link", { name: "← Suite runs" }).click();
  await expect(list).toBeVisible();
});

test("a person reaches every suite run, past the first page and past 90 days, and opens an old one", async ({
  page,
  journey,
}) => {
  const suites = workshopHistory().tests?.suites ?? [];
  await journey.explorer(SUITES);
  await page.getByRole("combobox", { name: "Dates" }).selectOption({ label: "All dates" });
  const rows = page.getByRole("list", { name: "Suite runs, newest first" }).getByRole("listitem");
  await expect(rows).toHaveCount(20);
  await page.getByRole("button", { name: "Show more" }).click();
  await expect(rows).toHaveCount(suites.length);
  await expect(page.getByRole("button", { name: "Show more" })).toHaveCount(0);
  await rows.last().getByRole("link").click();
  const table = page.getByRole("table", { name: CASES });
  await expect(table.getByRole("link", { name: "float_total_30", exact: true })).toBeVisible();
  await expect(table.getByRole("row")).toHaveCount(2);
});

test.describe("over the committed example documents", () => {
  test.use({ history: "example" });
  test("a lint run a newer llmlint recorded names the version needed", async ({ page, journey }) => {
    const name = encodeURIComponent("declined card message loses its advice");
    await journey.explorer(`${SUITES}/20260706T101500Z-a1b2c/${name}`);
    await expect(page.getByText("Reading its lint run needs llmlint 0.5.0 or later.")).toBeVisible();
  });
});
