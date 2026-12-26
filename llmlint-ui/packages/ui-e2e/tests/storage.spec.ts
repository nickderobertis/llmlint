import { bytesOf, LONG_REPOSITORY } from "@llmlint/ui-fixtures";
import { expect, overflowing, test } from "../support/journey.ts";

const isPrune = (body: unknown): body is { apply: boolean } =>
  typeof body === "object" && body !== null && "apply" in body && typeof body.apply === "boolean";

/** The server's own way to refuse a request. */
const refusal = (message: string) => ({
  status: 403,
  headers: { "content-type": "application/json" },
  body: JSON.stringify({ error: { code: "removal-off", message } }),
});

const prunes = (asked: readonly { method: string; path: string; body: unknown }[]) =>
  asked.filter(({ method }) => method === "POST").map(({ path, body }) => ({ path, body }));

test("a removal is previewed and then confirmed for one tool, and leaves the other's figures", async ({
  page,
  journey,
}) => {
  await journey.explorer("/storage");
  const llmlint = page.getByRole("region", { name: "llmlint storage" });
  const tests = page.getByRole("region", { name: "llmlint-test storage" });
  await expect(tests).toContainText("32 suite runs");
  const testsBefore = await tests.innerText();
  const runs = journey.server.history.runs.length;
  await llmlint.getByRole("button", { name: "Remove old runs" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("combobox", { name: "Older than" }).selectOption({ label: "90 days" });
  await dialog.getByRole("combobox", { name: "In", exact: true }).selectOption({ label: "acme/docs" });
  const before = "2026-04-07T15:00:00Z";
  const going = journey.server.history.runs.filter(
    (run) => run.repository?.endsWith("/docs") && Date.parse(run.timestamp) < Date.parse(before),
  ).length;
  await expect(dialog).toContainText(`Remove ${going} of llmlint’s runs?`);
  await expect(dialog).toContainText(
    `This frees ${((going * bytesOf()) / 1_000_000).toFixed(1)} MB. ${runs - going} of llmlint’s runs stay.`,
  );
  const query = { before, repository: "github.example.com/acme/docs" };
  expect(prunes(journey.server.asked).at(-1)).toEqual({ path: "/prune", body: { ...query, apply: false } });
  expect(journey.server.history.runs).toHaveLength(runs);
  await dialog.getByRole("button", { name: `Remove ${going} llmlint runs` }).click();
  await expect(dialog).toHaveCount(0);
  await expect(llmlint).toContainText(`in ${runs - going} runs`);
  expect(prunes(journey.server.asked).at(-1)).toEqual({ path: "/prune", body: { ...query, apply: true } });
  expect(prunes(journey.server.asked).some(({ path }) => path === "/tests/prune")).toBe(false);
  expect(await tests.innerText()).toBe(testsBefore);

  const llmlintBefore = await llmlint.innerText();
  await tests.getByRole("button", { name: "Remove old suite runs" }).click();
  await expect(dialog).toContainText("of llmlint-test’s suite runs?");
  await dialog.getByRole("button", { name: /^Remove \d+ llmlint-test suite runs$/ }).click();
  await expect(dialog).toHaveCount(0);
  await expect(tests).not.toContainText("32 suite runs");
  expect(prunes(journey.server.asked).slice(-2)).toEqual([
    { path: "/tests/prune", body: { before: "2026-06-06T15:00:00Z", apply: false } },
    { path: "/tests/prune", body: { before: "2026-06-06T15:00:00Z", apply: true } },
  ]);
  expect(await llmlint.innerText()).toBe(llmlintBefore);
});

test("the dialog works by keyboard, and Escape closes it with nothing removed", async ({ page, journey }) => {
  await journey.explorer("/storage");
  const opener = page.getByRole("button", { name: "Remove old runs" });
  await opener.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText(/Remove \d+ of llmlint’s runs\?/);
  await expect(dialog.getByRole("combobox", { name: "Older than" })).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(opener).toBeFocused();
  expect(prunes(journey.server.asked).every(({ body }) => isPrune(body) && !body.apply)).toBe(true);
});

test("a source that removes nothing still shows what each tool takes, and offers no removal", async ({
  page,
  journey,
}) => {
  await journey.explorer("/storage", "no-removal");
  for (const [tool, runs] of [
    ["llmlint", `${journey.server.history.runs.length} runs`],
    ["llmlint-test", `${journey.server.history.tests?.suites.length} suite runs`],
  ] as const) {
    const storage = page.getByRole("region", { name: `${tool} storage` });
    await expect(storage).toContainText(`in ${runs}`);
    await expect(storage.getByRole("table", { name: `${tool} by repository` })).toBeVisible();
  }
  await expect(page.getByRole("button", { name: /^Remove/ })).toHaveCount(0);
});

test("a refused removal shows the server's words and keeps the dialog", async ({ page, journey }) => {
  journey.server.intercept = ({ body }) =>
    isPrune(body) && body.apply ? refusal("this server removes nothing") : undefined;
  await journey.explorer("/storage");
  await page.getByRole("button", { name: "Remove old runs" }).click();
  await page.getByRole("button", { name: /^Remove \d+ llmlint runs$/ }).click();
  await expect(page.getByRole("dialog").getByRole("alert")).toHaveText("this server removes nothing");
});

for (const [how, late] of [
  ["done", () => undefined],
  ["refused", () => refusal("the history is locked")],
] as const) {
  test(`a removal under way cannot be left or asked for twice, until it is ${how}`, async ({ page, journey }) => {
    let answer = (): void => undefined;
    const held = new Promise<undefined>((done) => {
      answer = () => done(undefined);
    });
    journey.server.intercept = ({ body }) => (isPrune(body) && body.apply ? held.then(late) : undefined);
    await journey.explorer("/storage");
    const opener = page.getByRole("button", { name: "Remove old runs" });
    await opener.click();
    const dialog = page.getByRole("dialog");
    const removal = dialog.getByRole("button", { name: /^Remove \d+ llmlint runs$/ });
    await removal.click();
    await expect(dialog.getByRole("button", { name: "Removing…" })).toBeDisabled();
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeDisabled();
    // A browser lets a page refuse the first Escape alone.
    for (const _ of [1, 2, 3]) await page.keyboard.press("Escape");
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole("button", { name: "Removing…" })).toBeDisabled();
    answer();
    if (how === "done") {
      await expect(dialog).toHaveCount(0);
    } else {
      await expect(dialog.getByRole("alert")).toHaveText("the history is locked");
      await expect(removal).toBeEnabled();
      await page.keyboard.press("Escape");
      await expect(dialog).toHaveCount(0);
      await opener.click();
      await expect(removal).toBeEnabled();
    }
    expect(prunes(journey.server.asked).filter(({ body }) => isPrune(body) && body.apply)).toHaveLength(1);
  });
}

test("a choice no run is old enough for removes nothing, and another that has some can", async ({ page, journey }) => {
  await journey.explorer("/storage");
  await page.getByRole("button", { name: "Remove old runs" }).click();
  const dialog = page.getByRole("dialog");
  const age = dialog.getByRole("combobox", { name: "Older than" });
  await age.selectOption({ label: "a year" });
  await expect(dialog).toContainText("Remove 0 of llmlint’s runs?");
  await expect(dialog).toContainText(
    `This frees 0 bytes. ${journey.server.history.runs.length} of llmlint’s runs stay.`,
  );
  await expect(dialog.getByRole("button", { name: "Remove 0 llmlint runs" })).toBeDisabled();
  await age.selectOption({ label: "30 days" });
  await expect(dialog.getByRole("button", { name: /^Remove [1-9]\d* llmlint runs$/ })).toBeEnabled();
});

test("a count that is refused offers no removal, and another choice counts again", async ({ page, journey }) => {
  journey.server.intercept = ({ body }) => (isPrune(body) ? refusal("the history is locked") : undefined);
  await journey.explorer("/storage");
  await page.getByRole("button", { name: "Remove old runs" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("alert")).toHaveText("the history is locked");
  await expect(dialog.getByRole("button", { name: /^Remove/ })).toBeDisabled();
  journey.server.intercept = undefined;
  await dialog.getByRole("combobox", { name: "Older than" }).selectOption({ label: "90 days" });
  await expect(dialog.getByRole("alert")).toHaveCount(0);
  await expect(dialog.getByRole("button", { name: /^Remove \d+ llmlint runs$/ })).toBeEnabled();
});

for (const [how, late] of [
  ["answered", () => undefined],
  ["refused", () => refusal("too slow")],
] as const) {
  test(`a count ${how} after another choice was made changes nothing`, async ({ page, journey }) => {
    let answer = (): void => undefined;
    const held = new Promise<undefined>((done) => {
      answer = () => done(undefined);
    });
    let counts = 0;
    journey.server.intercept = ({ body }) => {
      if (!isPrune(body)) return undefined;
      counts += 1;
      return counts === 1 ? held.then(late) : undefined;
    };
    await journey.explorer("/storage");
    await page.getByRole("button", { name: "Remove old runs" }).click();
    const dialog = page.getByRole("dialog");
    const { runs } = journey.server.history;
    const old = runs.filter((run) => Date.parse(run.timestamp) < Date.parse("2026-04-07T15:00:00Z")).length;
    await dialog.getByRole("combobox", { name: "Older than" }).selectOption({ label: "90 days" });
    await expect(dialog).toContainText(`Remove ${old} of llmlint’s runs?`);
    const first = page.waitForResponse("**/api/prune");
    answer();
    await first;
    await page.waitForLoadState("networkidle");
    await expect(dialog).toContainText(`Remove ${old} of llmlint’s runs?`);
    await expect(dialog.getByRole("alert")).toHaveCount(0);
    await expect(dialog.getByRole("button", { name: `Remove ${old} llmlint runs` })).toBeEnabled();
  });
}

test.describe("over 40 repositories", () => {
  test.use({ history: "busy" });
  for (const width of [1440, 390]) {
    test(`every name shows whole at ${width} px`, async ({ page, journey }) => {
      await page.setViewportSize({ width, height: 900 });
      await journey.explorer("/storage");
      for (const tool of ["llmlint", "llmlint-test"]) {
        const table = page.getByRole("table", { name: `${tool} by repository`, exact: true });
        await expect(table.getByRole("row")).toHaveCount(41);
        await expect(table.getByText(LONG_REPOSITORY.replace(/^[^/]+\//, ""), { exact: true })).toBeVisible();
      }
      expect(await overflowing(page, page.getByRole("main"))).toEqual([]);
    });
  }
});
