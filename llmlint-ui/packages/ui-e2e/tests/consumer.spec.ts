import { BRAND_EXAMPLES, BRAND_RULES, FAILING_WORDS } from "@llmlint/ui-fixtures";
import type { Page } from "@playwright/test";
import { expect, test } from "../support/journey.ts";

/** Open the other product's page with its documents written in, and answer every request it made. */
async function openBrand(page: Page, url: string, query = ""): Promise<string[]> {
  await page.addInitScript((handed) => Object.assign(window, { handed }), {
    ruleSet: BRAND_RULES,
    examples: BRAND_EXAMPLES,
  });
  const requests: string[] = [];
  page.on("request", (request) => requests.push(new URL(request.url()).pathname));
  await page.goto(`${url}/brand.html?${query}`);
  await expect(page.getByRole("article")).toHaveCount(3);
  await page.waitForLoadState("networkidle");
  return requests;
}

test("three chosen rules show in the product's own cards and links, with no request and none of our look", async ({
  page,
  journey,
}) => {
  const requests = await openBrand(page, journey.server.url);
  await expect(page.getByRole("article").getByRole("heading")).toHaveText([
    "Every brewing note has minutes and degrees.",
    "Name a flavour a person already knows.",
    "Say where the leaf grew, never only the country.",
  ]);
  await expect(page.getByText("A rule the page leaves out.")).toHaveCount(0);
  for (const card of await page.getByRole("article").all()) {
    await expect(card.getByRole("figure")).toHaveCount(2);
    await expect(card.getByText("We write", { exact: true })).toBeVisible();
    await expect(card.getByText("We do not write", { exact: true })).toBeVisible();
  }
  const link = page.getByRole("link", { name: "Read the full rule" }).first();
  await expect(link).toHaveAttribute("data-brand-link", "");
  await expect(link).toHaveAttribute("href", BRAND_RULES.rules[1]?.url ?? "");

  expect(journey.server.asked).toEqual([]);
  expect(requests.filter((path) => !/^\/(brand\.html|assets\/)/.test(path))).toEqual([]);
  const styles = await page.evaluate(() =>
    [...document.styleSheets].flatMap((sheet) => [...sheet.cssRules].map((rule) => rule.cssText)).join("\n"),
  );
  expect(styles).toContain("Georgia");
  expect(styles).not.toContain("llmlint-");
  const scripts = await Promise.all(
    requests
      .filter((path) => path.endsWith(".js"))
      .map(async (path) => (await page.request.get(journey.server.url + path)).text()),
  );
  expect(scripts.length).toBeGreaterThan(0);
  for (const script of scripts) expect(script).not.toContain("data-turn-id");
});

test("an example is a card of the words at its range and the reason, with no diff marker", async ({
  page,
  journey,
}) => {
  await openBrand(page, journey.server.url);
  const card = page.getByRole("article", { name: "give_time_and_heat" });
  const failing = card.getByRole("figure").filter({ hasText: "We do not write" });
  await expect(failing.getByRole("blockquote")).toHaveText(FAILING_WORDS);
  await expect(failing.getByRole("paragraph")).toHaveText("A new drinker cannot follow it.");
  expect(await failing.innerText()).not.toMatch(/^[+-]|@@|labels\//m);
  // One that names no place is given the first change in a file its rule covers, not in the notes.
  const unplaced = page.getByRole("article", { name: "name_the_garden" }).getByRole("blockquote").first();
  await expect(unplaced).toHaveText("# Tea A new label.");
});

test("in the default look an example shows its lines and reason, and opens to its whole diff", async ({
  page,
  journey,
}) => {
  await openBrand(page, journey.server.url, "default-look");
  const example = page
    .getByRole("article", { name: "give_time_and_heat" })
    .getByRole("figure")
    .filter({ hasText: "Fails" });
  const lines = example.getByRole("code");
  await expect(lines).toHaveText(
    [" ## To brew", "-Three minutes.", `+Pour. ${FAILING_WORDS}`, "+Then share.", "  End."].map((line) =>
      line.replace(/^ {2}/, " "),
    ),
  );
  await expect(example.getByText("A new drinker cannot follow it.").last()).toBeVisible();
  await expect(example).not.toContainText("notes/todo.txt");
  await example.getByRole("button", { name: "Whole diff" }).click();
  await expect(example).toContainText("notes/todo.txt");
  await expect(example).toContainText("A new label.");

  const unplaced = page.getByRole("article", { name: "name_the_garden" }).getByRole("figure").first();
  await expect(unplaced.getByRole("code")).toHaveText([" # Tea", "+A new label."]);
  await unplaced.getByRole("button", { name: "Whole diff" }).click();
  await expect(unplaced).toContainText("Picked at Upper Marrow.");
});
