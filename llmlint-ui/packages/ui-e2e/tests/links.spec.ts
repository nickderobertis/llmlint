import { RULES, RUN } from "@llmlint/ui-fixtures";
import { expect, test } from "../support/journey.ts";

const LISTS = [
  { address: "/runs", what: "runs", link: /^Commit/ },
  { address: "/rules", what: "rules", link: /definition/ },
  { address: `/rules/${encodeURIComponent(RULES.errors.id)}`, what: "evaluations", link: /^Commit/ },
  { address: "/cases/suites/suite-newest", what: "cases", link: /^Commit/ },
];

test.describe("while links are being made", () => {
  test.use({ change: { to: (history) => ({ ...history, links: { pendingFor: 2 } }) } });
  for (const { address, what, link } of LISTS) {
    test(`the ${what} are shown and open at once, and their links arrive in place`, async ({ page, journey }) => {
      await journey.explorer(address);
      const table = page.getByRole("table").last();
      await expect(table).toBeVisible();
      await expect(table.getByRole("link", { name: link })).toHaveCount(0);
      expect(await table.getByRole("link").count()).toBeGreaterThan(0);
      const before = await table
        .getByRole("row")
        .evaluateAll((rows) => rows.map((row) => row.getBoundingClientRect().top));
      await expect(table.getByRole("link", { name: link }).first()).toHaveAttribute("href", /^https:/);
      const after = await table
        .getByRole("row")
        .evaluateAll((rows) => rows.map((row) => row.getBoundingClientRect().top));
      expect(after).toEqual(before);
    });
  }

  test("a row opens before its links are there", async ({ page, journey }) => {
    await journey.explorer("/runs");
    await page.getByRole("link", { name: "Today 10:12" }).click();
    await expect(page.getByRole("article", { name: "Run" })).toContainText("2 of 4 failed");
  });
});

test.describe("while links never come", () => {
  test.use({ change: { to: (history) => ({ ...history, links: { pendingFor: 1_000 } }) } });
  test("the question is asked again for five seconds in all, and then no more", async ({ page, journey }) => {
    await journey.explorer("/runs");
    await expect(page.getByRole("table")).toBeVisible();
    const asked = () => journey.server.asked.filter(({ path }) => path === "/runs").length;
    await expect.poll(asked, { timeout: 10_000 }).toBe(6);
    await page.waitForTimeout(1_500);
    expect(asked()).toBe(6);
  });
});

test.describe("where links cannot be made", () => {
  test.use({ change: { to: (history) => ({ ...history, links: "unavailable" }) } });
  test("no address is shown, and the overview says why once", async ({ page, journey }) => {
    await journey.explorer();
    await expect(
      page.getByText(
        "Nothing here links to its source: onevcs is too old to make links. Links need onevcs 0.41.0 or later, and 0.30.0 is installed.",
      ),
    ).toHaveCount(1);
    for (const address of ["/runs", "/rules", `/runs/${RUN.six}`]) {
      await journey.explorer(address);
      await expect(
        page.getByRole("main").getByText("acme/shared-rules").or(page.getByRole("table")).first(),
      ).toBeVisible();
      const links = await page.getByRole("link").evaluateAll((all) => all.map((link) => link.getAttribute("href")));
      expect(links.filter((href) => !href?.startsWith("#"))).toEqual([]);
      await expect(page.getByText("Nothing here links to its source")).toHaveCount(0);
    }
  });
});
