// llmlint: ignore-file[e2e_not_mocked] each script here is an install a person can have and no released one can be made to be on demand: an onevcs that is slow, too old or failing, an llmlint-test of a later document version or that hangs; what is under test is the real page, server, llmlint and llmlint-test
// What a machine may lack, and what may be slow, missing or too old beside the page.
import { existsSync, readFileSync } from "node:fs";
import type { HistoryList } from "@llmlint/sdk/types";
import type { Page } from "@playwright/test";
import { casePage, expect, heading, requests, rowsOf, rulePage, tabs, test } from "../support/journey.ts";
import { ONEVCS, released } from "../support/machine.ts";

const outside = (page: Page) => page.getByRole("main").locator('a[href^="http"]');

/** What each of llmlint's pages holds once it is whole, over the machine as recorded. */
async function wholeWithoutTests(page: Page, journey: { goto: (address: string) => Promise<void> }, failing: string) {
  const whole: [string, () => Promise<void>][] = [
    ["", () => expect(rowsOf(page, "Repositories")).toHaveCount(3)],
    ["/rules", () => expect(rowsOf(page)).toHaveCount(6)],
    [rulePage(), () => expect(rowsOf(page, "History, newest first")).toHaveCount(4)],
    ["/runs", () => expect(rowsOf(page)).toHaveCount(4)],
    [`/runs/${failing}`, () => expect(page.getByRole("article", { name: "Run" })).toContainText("2 of 2 failed")],
    [`/runs/${failing}/conversations/0`, () => expect(page.getByText("Evaluate each rule against")).toBeVisible()],
    ["/storage", () => expect(page.getByRole("region", { name: "llmlint storage" })).toContainText("4 runs")],
  ];
  for (const [address, holds] of whole) {
    await journey.goto(address);
    await holds();
    await expect(page.getByRole("alert")).toHaveCount(0);
  }
}

test("an older llmlint's runs are listed with their outcomes and say what was not recorded", async ({
  page,
  journey,
}) => {
  const { machine } = journey;
  // The older one judges by no path outside its own repository, and keeps its records its own way.
  await machine.lint("billing", released("llmlint", "older-llmlint-cli-version"));
  const { rows } = await machine.llmlint<HistoryList>("runs");
  // By what it is: a run of the same second may stand before it.
  const older = rows.filter(({ recorded }) => recorded === "outcomes-only");
  expect(older).toHaveLength(1);
  await journey.open("/runs");
  await expect(rowsOf(page)).toHaveCount(5);
  const row = rowsOf(page).filter({ has: page.locator(`a[href="#/runs/${older[0]?.id}"]`) });
  await expect(row).toContainText("0 of 3 failed");
  await expect(row).toContainText("Not recorded");
  await row.getByRole("link", { name: /^Today/ }).click();
  const run = page.getByRole("article", { name: "Run" });
  await expect(run).toContainText("0 of 3 failed");
  await expect(run).toContainText(/not recorded/i);
  await expect(run).toContainText("money_is_exact");
});

test("a run with no conversation names the setting that keeps them", async ({ page, journey }) => {
  await journey.open(`/runs/${journey.machine.about.runs.unkept}/conversations/0`);
  const conversation = page.getByRole("region", { name: "Conversation", exact: true }).first();
  await expect(conversation).toContainText("Conversation not recorded");
  await conversation.getByRole("button", { name: "How to record conversations" }).click();
  await expect(conversation).toContainText(/history/);
});

test("an idle page asks nothing, and a new run is there once the person returns", async ({ page, journey }) => {
  const asked = requests(page);
  await page.clock.install();
  await journey.open("/runs");
  await expect(rowsOf(page)).toHaveCount(4);
  await expect(page.getByRole("main").locator('a[href^="https:"]').first()).toBeVisible();
  await page.waitForLoadState("networkidle");
  const before = asked.length;
  await journey.machine.lint("shop");
  // An hour of every timer the page could have set, and time for a question to be sent.
  await page.clock.runFor(60 * 60 * 1000);
  await page.waitForTimeout(500);
  expect(asked).toHaveLength(before);
  await expect(rowsOf(page)).toHaveCount(4);
  // llmlint: ignore-block[tests_mirror_real_usage] a headless browser never hides a page, so neither a second tab nor another window makes it say that somebody came back; these are the two events it then sends
  await page.evaluate(() => {
    document.dispatchEvent(new Event("visibilitychange"));
    window.dispatchEvent(new Event("focus"));
  });
  // llmlint: ignore-end[tests_mirror_real_usage]
  await expect(rowsOf(page)).toHaveCount(5);
  await journey.machine.lint("shop");
  await page.getByRole("button", { name: "Refresh" }).click();
  await expect(rowsOf(page)).toHaveCount(6);
});

test("with no llmlint-test no page shows a sign of one, and nothing of it is asked", async ({ page, journey }) => {
  const asked = requests(page);
  await journey.open("", { llmlintTest: null });
  const { failing } = journey.machine.about.runs;
  for (const address of ["", "/rules", rulePage(), "/runs", `/runs/${failing}`, "/storage", casePage("bare_word")]) {
    await journey.goto(address);
    await expect(heading(page)).toBeVisible();
    await page.waitForLoadState("networkidle");
    await expect(tabs(page)).toHaveText(["Overview", "Rules", "Runs", "Storage"]);
    // The claim is about every word of the page, so it is read whole.
    expect(await page.locator("body").innerText()).not.toMatch(/\btest (case|run)|\bsuite|llmlint-test/i);
  }
  await wholeWithoutTests(page, journey, failing);
  expect([...new Set(asked.filter((route) => route.startsWith("/tests")))]).toEqual(["/tests"]);
});

test("an llmlint-test of later documents is named with the version needed, on its page alone", async ({
  page,
  journey,
}) => {
  const llmlintTest = journey.machine.program(
    "llmlint-test",
    `[ "$1" = --version ] && echo "llmlint-test 9.1.0" || echo '{"schema_version": 2}'`,
  );
  await journey.open("/cases", { llmlintTest });
  const main = page.getByRole("main");
  await expect(main).toContainText("llmlint-test 9.1.0 is installed, and this page cannot read its documents.");
  await expect(main).toContainText("It reads those of llmlint-test 0.2.4 or later.");
  await wholeWithoutTests(page, journey, journey.machine.about.runs.failing);
  await expect(main).not.toContainText("9.1.0");
});

test("while an llmlint-test hangs, every page has llmlint's part and can be used", async ({ page, journey }) => {
  const llmlintTest = journey.machine.program("llmlint-test", "exec sleep 600");
  await journey.open("", { llmlintTest });
  await wholeWithoutTests(page, journey, journey.machine.about.runs.failing);
  await journey.goto(rulePage());
  await page.getByRole("combobox", { name: "Outcome" }).selectOption({ label: "Failed" });
  await expect(rowsOf(page, "History, newest first")).toHaveCount(1);
  await tabs(page).filter({ hasText: "Storage" }).click();
  await page.getByRole("button", { name: "Remove old runs" }).click();
  await expect(page.getByRole("dialog")).toContainText("Remove 0 of llmlint’s runs?");
});

test("a slow onevcs holds up no row, and the links follow by themselves", async ({ page, journey }) => {
  const { machine } = journey;
  const starts = machine.at("onevcs-starts");
  const onevcs = machine.program("onevcs", `echo start >> '${starts}'\nsleep 2\nexec '${ONEVCS}' "$@"`);
  await journey.open("/runs", { onevcs });
  await expect(rowsOf(page)).toHaveCount(4);
  await expect(outside(page)).toHaveCount(0);
  await expect(rowsOf(page).getByRole("link", { name: /^Commit/ })).toHaveCount(3);
  expect(readFileSync(starts, "utf8").trim().split("\n")).toHaveLength(1);
});

const CANNOT = {
  none: { script: undefined, reason: "onevcs is not on PATH", found: undefined },
  "too old": {
    script: `[ "$1" = --version ] && echo "onevcs 0.30.0" && exit 0\necho "error: unrecognized subcommand 'link'" >&2\nexit 2`,
    reason: "this onevcs could not answer `onevcs link`",
    found: "0.30.0",
  },
  failing: { script: "exit 1", reason: "this onevcs could not answer `onevcs link`", found: undefined },
};
for (const [name, { script, reason, found }] of Object.entries(CANNOT)) {
  test(`with an onevcs that is ${name} every page is whole, and the overview says why there are no links`, async ({
    page,
    journey,
  }) => {
    const { machine } = journey;
    const starts = machine.at("onevcs-starts");
    const onevcs = script ? machine.program("onevcs", `echo "$1" >> '${starts}'\n${script}`) : null;
    await journey.open("", { onevcs });
    const why = page.getByText(/^Nothing here links to its source/);
    await expect(why).toHaveCount(1);
    await expect(why).toContainText(reason);
    await expect(why).toContainText("Links need onevcs 0.80.0 or later");
    if (found) await expect(why).toContainText(`and ${found} is installed`);
    await wholeWithoutTests(page, journey, machine.about.runs.failing);
    await journey.goto("/rules");
    await expect(rowsOf(page)).toHaveCount(6);
    await expect(outside(page)).toHaveCount(0);
    await expect(why).toHaveCount(0);
    const asked = existsSync(starts) ? readFileSync(starts, "utf8").split("\n") : [];
    expect(asked.filter((word) => word === "link")).toHaveLength(script ? 1 : 0);
  });
}

test("the page is asked for again at each visit, and the files it names are kept", async ({ request, journey }) => {
  const { url } = await journey.open();
  const page = await request.get(url);
  expect(page.headers()["cache-control"]).toBe("no-cache");
  const [, script] = /src="\.?(\/assets\/[^"]+\.js)"/.exec(await page.text()) ?? [];
  const file = await request.get(`${url}${script}`);
  expect(file.status()).toBe(200);
  expect(file.headers()["cache-control"]).toBe("public, max-age=31536000, immutable");
  // What only looks whether it is there is told the same, without it.
  const looked = await request.head(url);
  expect(looked.status()).toBe(200);
  expect(looked.headers()["cache-control"]).toBe("no-cache");
  expect((await looked.body()).length).toBe(0);
});
