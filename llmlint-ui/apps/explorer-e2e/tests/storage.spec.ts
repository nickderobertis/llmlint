import type { HistoryUsage } from "@llmlint/sdk/types";
import type { TestUsage } from "@llmlint/test-sdk";
import type { Page } from "@playwright/test";
import { expect, test } from "../support/journey.ts";

/** `bytes` as the page writes them. */
const written = (bytes: number) => (bytes < 1000 ? `${bytes} bytes` : `${(bytes / 1000).toFixed(1)} KB`);

const panel = (page: Page, tool: string) => page.getByRole("region", { name: `${tool} storage` });

test("each tool's space is its own command's figure, apart and by repository", async ({ page, journey }) => {
  await journey.open("/storage");
  const { machine } = journey;
  const own = await machine.llmlint<HistoryUsage>("usage");
  await expect(panel(page, "llmlint")).toContainText(`${written(own.bytes)} in ${own.runs} runs`);
  for (const { repository, runs, bytes } of own.repositories) {
    const row = panel(page, "llmlint")
      .getByRole("row")
      .filter({ hasText: repository?.replace("github.com/", "") ?? "" });
    await expect(row.getByRole("cell")).toHaveText([/acme/, String(runs), written(bytes)]);
  }
  const tests = await machine.llmlintTest<TestUsage>("usage");
  await expect(panel(page, "llmlint-test")).toContainText(`${written(tests.bytes)} in ${tests.suites} suite runs`);
});

test("removing asks first, takes what it named from that tool alone, and Cancel takes nothing", async ({
  page,
  journey,
}) => {
  const { machine } = journey;
  await journey.open("/storage");
  // Every run is of today, so a day that is over is the only one they are older than.
  await page.clock.setFixedTime(new Date(Date.now() + 40 * 24 * 60 * 60 * 1000));
  const usage = () => machine.llmlint<HistoryUsage>("usage");
  const tests = () => machine.llmlintTest<TestUsage>("usage");
  const dialog = page.getByRole("dialog");

  await panel(page, "llmlint").getByRole("button", { name: "Remove old runs" }).click();
  await expect(dialog).toContainText("Remove 4 of llmlint’s runs?");
  await dialog.getByRole("combobox", { name: "In" }).selectOption({ label: "acme/shop" });
  await expect(dialog).toContainText("Remove 2 of llmlint’s runs?");
  await expect(dialog).toContainText("2 of llmlint’s runs stay");
  expect((await usage()).runs).toBe(4);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);
  expect((await usage()).runs).toBe(4);

  await panel(page, "llmlint").getByRole("button", { name: "Remove old runs" }).click();
  await dialog.getByRole("combobox", { name: "In" }).selectOption({ label: "acme/shop" });
  await dialog.getByRole("button", { name: "Remove 2 llmlint runs" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(panel(page, "llmlint")).toContainText("in 2 runs");
  const left = await usage();
  expect(left.repositories.map(({ repository }) => repository).sort()).toEqual([
    "github.com/acme/billing",
    "github.com/acme/shared-rules",
  ]);
  expect((await tests()).suites).toBe(2);

  await panel(page, "llmlint-test").getByRole("button", { name: "Remove old suite runs" }).click();
  await expect(dialog).toContainText("Remove 2 of llmlint-test’s suite runs?");
  await dialog.getByRole("button", { name: /^Remove 2/ }).click();
  await expect(dialog).toHaveCount(0);
  expect((await tests()).suites).toBe(0);
  expect((await usage()).runs).toBe(2);
});

test("a page of another site can neither read an answer nor have a run removed", async ({ page, journey }) => {
  const other = await journey.machine.serve();
  const { url } = await journey.open("/runs");
  await page.goto(`${other.url}/#/runs`);
  const tried = await page.evaluate(async (url) => {
    const reach = async (path: string, init?: RequestInit) => {
      try {
        return (await fetch(`${url}/api${path}`, init)).status;
      } catch {
        return "refused by the browser";
      }
    };
    const body = JSON.stringify({ keep: 0, apply: true });
    return [
      await reach("/runs"),
      await reach("/prune", { method: "POST", headers: { "content-type": "application/json" }, body }),
      await reach("/prune", { method: "POST", mode: "no-cors", body }),
    ];
  }, url);
  // Its own policy lets it reach nothing but itself, whatever the other end would say.
  expect(tried).toEqual(Array(3).fill("refused by the browser"));
  expect((await journey.machine.llmlint<HistoryUsage>("usage")).runs).toBe(4);
});
