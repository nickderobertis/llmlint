import { RULES, repo, workshopHistory } from "@llmlint/ui-fixtures";
import { expect, test } from "../support/journey.ts";

/** Every rule of the workshop as last seen, by id. */
function everyRule() {
  const { runs, declared } = workshopHistory();
  const oldest = [...runs].sort((a, b) => Date.parse(a.timestamp) - Date.parse(b.timestamp));
  const rules = [
    ...declared.map((each) => each.definition),
    ...oldest.flatMap(
      (run) => run.rule_set?.rules.filter((rule) => run.outcomes.some((o) => o.rule_id === rule.id)) ?? [],
    ),
  ];
  return [...new Map(rules.map((rule) => [rule.id, rule])).values()];
}

test("every rule is listed once, under its rule set, with its version and definition", async ({ page, journey }) => {
  await journey.explorer("/rules");
  const rows = page.getByRole("row").filter({ has: page.getByRole("cell") });
  const more = page.getByRole("button", { name: "Show more" });
  await expect(rows).toHaveCount(50);
  while (await more.isVisible()) {
    const before = await rows.count();
    await more.click();
    await expect.poll(() => rows.count()).toBeGreaterThan(before);
  }
  const rules = everyRule();
  await expect(rows).toHaveCount(rules.length);
  const sources = [...new Map(rules.map((rule) => [rule.source.id, rule.source])).values()];
  await expect(page.getByRole("table")).toHaveCount(sources.length);
  for (const source of sources) {
    const heading = page.getByRole("heading", { name: `${source.repository?.replace(/^[^/]+\//, "")} ` });
    await expect(heading).toContainText(
      source.version ? `plugin v${source.version}` : `own rules at ${source.ref?.slice(0, 7)}`,
    );
    const own = rules.filter((rule) => rule.source.id === source.id);
    const shown = await page
      .getByRole("table", { name: `Rules from ${source.id}` })
      .getByRole("row")
      .filter({ has: page.getByRole("cell") })
      .evaluateAll((each) =>
        each.map((row) => [...row.querySelectorAll("a")].map((link) => [link.textContent, link.href])),
      );
    expect(shown.map((links) => links[0]?.[0]).sort()).toEqual(own.map((rule) => rule.name).sort());
    for (const links of shown) {
      expect(links.at(-1)?.[1]).toBe(own.find((rule) => rule.name === links[0]?.[0])?.url);
    }
  }
});

test("a person finds a rule by name, opens it and comes back to the search", async ({ page, journey }) => {
  await journey.explorer("/rules");
  await page.getByRole("searchbox", { name: "Search rules" }).fill("errors_name");
  await expect(page.getByRole("row").filter({ has: page.getByRole("cell") })).toHaveCount(1);
  await page.getByRole("link", { name: "errors_name_next_action" }).click();
  const rule = page.getByRole("region", { name: "The rule" });
  await expect(rule).toContainText(RULES.errors.description);
  await expect(rule).toContainText("plugin v2.1.0");
  await expect(rule).toContainText("src/** except **/*.test.*");
  await expect(rule).toContainText("judges by acme/storefront");
  await expect(rule.getByRole("link", { name: /^rules\/shared\.yml:14/ })).toHaveAttribute(
    "href",
    RULES.errors.url ?? "",
  );
  await page.goBack();
  await expect(page.getByRole("searchbox", { name: "Search rules" })).toHaveValue("errors_name");
  await page.getByRole("searchbox", { name: "Search rules" }).fill("no such rule");
  await expect(page.getByText("No rule matches “no such rule”")).toBeVisible();
});

test("the overview gives each repository, the rules that failed most and the latest runs", async ({
  page,
  journey,
}) => {
  await journey.explorer();
  const repositories = page.getByRole("table", { name: "Repositories" });
  await expect(repositories.getByRole("row")).toHaveCount(4);
  await expect(repositories).toContainText("acme/storefront");
  const most = page.getByRole("region", { name: "Rules that failed most" });
  await expect(most.getByRole("listitem").first()).toContainText("links_name_destination");
  await most.getByRole("link", { name: "errors_name_next_action" }).click();
  await expect(page.getByRole("region", { name: "The rule" })).toBeVisible();
  await page.goBack();
  await page.getByRole("table", { name: "Latest runs" }).getByRole("link", { name: "Today 10:12" }).click();
  await expect(page.getByRole("article", { name: "Run" })).toContainText("acme/storefront");
  expect(journey.server.asked.some(({ path }) => path.startsWith("/links"))).toBe(false);
});

test("a rule set reads as its rules under their source, from a live server too", async ({ page, journey }) => {
  await journey.gallery("view=ruleset");
  const rule = page.getByRole("article", { name: "money_is_exact" });
  await expect(rule).toContainText("An amount of money is never held as a float.");
  await expect(page.getByRole("article")).toHaveCount(everyRule().length);
  await journey.gallery(`view=card&id=${encodeURIComponent(RULES.images.id)}`);
  await expect(page.getByRole("article", { name: "images_have_alt" })).toContainText(
    repo("storefront").replace(/^[^/]+\//, ""),
  );
});
