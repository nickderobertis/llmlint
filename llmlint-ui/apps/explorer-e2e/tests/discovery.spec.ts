// Runs, suite runs and rules of another machine, through each tool's test discovery plugin.
import type { Page } from "@playwright/test";
import { expect, rowsOf, test } from "../support/journey.ts";
import { plugin, type Serving } from "../support/machine.ts";

const THEIR_RUN = "20260603T101112Z-0a1b2c3d-00112233445566778899aabb";
const THEIR_SUITE = "20260605T140000Z-0b1c2d3e-ffeeddccbbaa998877665544";

const withPlugins = (...options: string[]): Serving => ({
  args: [
    "--discovery",
    JSON.stringify(plugin("llmlint", ...options)),
    "--llmlint-test-set",
    `history.discovery=${JSON.stringify([plugin("llmlint-test", ...options)])}`,
  ],
});

/** Look again until `there` is, as a person waiting for another machine's runs does. */
async function lookUntil(page: Page, there: () => Promise<void>) {
  await expect(async () => {
    await page.getByRole("button", { name: "Refresh" }).click();
    await there();
  }).toPass({ timeout: 30_000 });
}

const every = (page: Page) => page.getByRole("combobox", { name: "Dates" }).selectOption({ label: "All dates" });

test("their runs, suite runs and rules name their source and open, and stay once it is out of reach", async ({
  page,
  journey,
}) => {
  await journey.open("/runs", withPlugins());
  await every(page);
  await lookUntil(page, () => expect(rowsOf(page)).toHaveCount(7, { timeout: 500 }));
  const theirs = rowsOf(page).filter({ hasText: "other-machine" });
  await expect(theirs).toHaveCount(3);
  await journey.goto(`/runs/${THEIR_RUN}`);
  const run = page.getByRole("article", { name: "Run" });
  await expect(run).toContainText("other-machine");
  await expect(run.getByRole("region", { name: "Diff" }).getByRole("region").first()).toContainText(/\+\d+ −\d+/);
  await journey.goto(`/runs/${THEIR_RUN}/conversations/0`);
  await expect(page.getByRole("region", { name: "Conversation", exact: true }).first()).toContainText("judged");
  await expect(page.getByText("Collapse turn").first()).toBeVisible();

  await journey.goto("/cases/suites");
  await every(page);
  const suites = page.getByRole("list", { name: "Suite runs, newest first" }).getByRole("listitem");
  await lookUntil(page, () => expect(suites).toHaveCount(4, { timeout: 500 }));
  await expect(suites.filter({ hasText: "other-machine" })).toHaveCount(2);
  await journey.goto(`/cases/suites/${THEIR_SUITE}/split`);
  await expect(page.getByRole("article", { name: "Run" })).toContainText(/\+\d+ −\d+/);
  await journey.goto(`/cases/suites/${THEIR_SUITE}/split/0`);
  await expect(page.getByText("Collapse turn").first()).toBeVisible();
  await journey.goto("/rules");
  await every(page);
  await expect(rowsOf(page).filter({ hasText: "errors_say" })).not.toHaveCount(0);

  // The same machine, whose plugins no longer answer.
  await journey.open("/runs", withPlugins("--as", "unreachable"));
  await every(page);
  await expect(rowsOf(page)).toHaveCount(7);
  await lookUntil(page, () =>
    expect(page.getByText(/other-machine.*unavailable/).first()).toBeVisible({ timeout: 500 }),
  );
  await expect(rowsOf(page)).toHaveCount(7);
  await journey.goto("/cases/suites");
  await every(page);
  await expect(suites).toHaveCount(4);
  await lookUntil(page, () =>
    expect(page.getByText(/other-machine.*unavailable/).first()).toBeVisible({ timeout: 500 }),
  );
  await journey.goto(`/runs/${THEIR_RUN}`);
  await expect(run.getByRole("region", { name: "Diff" })).toContainText("other-machine");
  await expect(run.getByRole("region", { name: "Failures" })).toBeVisible();
});

test("the storage page offers no removal of theirs", async ({ page, journey }) => {
  await journey.open("/storage", withPlugins());
  const sources = (tool: string) => page.getByRole("list", { name: `Other sources of ${tool}`, exact: true });
  for (const tool of ["llmlint", "llmlint-test"]) {
    await lookUntil(page, () => expect(sources(tool)).toContainText(/other-machine .*KB/, { timeout: 500 }));
  }
  await expect(page.getByRole("region", { name: "llmlint storage" })).toContainText("nothing of theirs can be removed");
  await page.clock.setFixedTime(new Date(Date.now() + 40 * 24 * 60 * 60 * 1000));
  const own = page.getByRole("region", { name: "llmlint storage" });
  await own.getByRole("button", { name: "Remove old runs" }).click();
  // This machine's four, of the seven listed.
  await expect(page.getByRole("dialog")).toContainText("Remove 4 of llmlint’s runs?");
  await expect(page.getByRole("dialog").getByRole("combobox", { name: "In" })).not.toContainText("other-machine");
});

test("a record of theirs that names a file or a session here opens neither", async ({ page, journey }) => {
  const { machine } = journey;
  const file = machine.at("shop/llmlint.yml");
  await journey.open("/runs", withPlugins("--path", file, "--session", "judge-1"));
  await every(page);
  await lookUntil(page, () => expect(rowsOf(page)).toHaveCount(7, { timeout: 500 }));
  await journey.goto(`/runs/${THEIR_RUN}`);
  await expect(page.getByRole("article", { name: "Run" })).toContainText("other-machine");
  await expect(page.locator('a[href^="javascript:"], a[href^="file:"]')).toHaveCount(0);
  await expect(page.getByRole("main")).not.toContainText("Money is counted in whole cents");
  await journey.goto(`/runs/${THEIR_RUN}/conversations/0`);
  await expect(page.getByRole("region", { name: "Conversation", exact: true }).first()).toContainText("judged");
  await expect(page.getByRole("main")).not.toContainText("Evaluate each rule against the target files");
});

test("while a plugin never answers, every page is there at once from what is here", async ({ page, journey }) => {
  await journey.open("/runs", withPlugins("--as", "hang"));
  await expect(rowsOf(page)).toHaveCount(4, { timeout: 5_000 });
  await journey.goto("/cases");
  await expect(rowsOf(page)).toHaveCount(4, { timeout: 5_000 });
});
