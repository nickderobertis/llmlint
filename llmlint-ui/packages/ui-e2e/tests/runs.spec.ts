import { example, PAYMENT, RUN, workshopHistory } from "@llmlint/ui-fixtures";
import type { Locator } from "@playwright/test";
import { expect, overflowing, test } from "../support/journey.ts";

const OUTCOMES = [
  ["Failed", "fail"],
  ["Errored", "errored"],
  ["Ignored", "ignored"],
  ["Skipped", "skipped"],
  ["Not relevant", "not_relevant"],
  ["Passed", "pass"],
] as const;

/** The number beside each outcome's word, in the order shown. */
const countsIn = async (list: Locator) =>
  (await list.getByRole("listitem").allInnerTexts()).map((text) => text.replace(/\s+/g, " ").trim());

test("a run's bar, counts and lists agree with its document, failures first", async ({ page, journey }) => {
  const document = workshopHistory().runs.find((run) => run.id === RUN.six);
  if (!document) throw new Error("the workshop holds no such run");
  await journey.gallery(`view=run&id=${RUN.six}`);
  const result = page.getByRole("region", { name: "Result" });
  await expect(result).toContainText("2 of 4 failed");
  expect(await countsIn(result.getByRole("list", { name: "Outcomes" }))).toEqual(
    OUTCOMES.map(([word, outcome]) => `${document.counts[outcome]} ${word}`),
  );
  const total = document.outcomes.length;
  // The bar is hidden from assistive technology, whose words are the counts beside it, so its parts have no role.
  const bar = await result.locator("rect[data-outcome]").evaluateAll((parts) =>
    parts.map((part) => ({
      outcome: part.getAttribute("data-outcome"),
      share: part.getBoundingClientRect().width / (part.parentElement?.getBoundingClientRect().width ?? 1),
    })),
  );
  expect(bar.map((part) => part.outcome)).toEqual(OUTCOMES.map(([, outcome]) => outcome));
  for (const { outcome, share } of bar) {
    const count = OUTCOMES.find(([, each]) => each === outcome)?.[1];
    expect(share, `${outcome}`).toBeCloseTo((count ? document.counts[count] : 0) / total, 2);
  }

  const failures = page.getByRole("region", { name: "Failures" });
  await expect(failures.getByRole("strong")).toHaveText([
    "buttons_have_labels",
    "errors_name_next_action",
    "copy_is_plain",
    "comments_explain_why",
  ]);

  const rules = page.getByRole("region", { name: "Rule set" });
  for (const group of await rules.getByRole("group").all()) await group.click({ position: { x: 5, y: 10 } });
  for (const rule of document.rule_set?.rules ?? []) {
    const row = rules.getByRole("listitem").filter({ hasText: rule.name });
    const word = OUTCOMES.find(
      ([, outcome]) => outcome === document.outcomes.find((each) => each.rule_id === rule.id)?.outcome,
    );
    await expect(row).toContainText(word?.[0] ?? "no outcome");
    await expect(row.getByRole("link", { name: "definition" })).toHaveAttribute("href", rule.url ?? "no address");
  }
});

test("a violation leads to its line in the diff, and one outside the diff says so", async ({ page, journey }) => {
  await journey.gallery(`view=run&id=${RUN.six}`);
  const failures = page.getByRole("region", { name: "Failures" });
  await failures.getByRole("button", { name: `${PAYMENT}:87` }).click();
  await expect(page.locator(":focus")).toContainText("<RetryIcon />");
  await expect(page.locator(":focus")).toBeInViewport();
  await expect(failures.getByText("README.md:14")).toBeVisible();
  await expect(failures.getByRole("button", { name: "README.md:14" })).toHaveCount(0);
  const diff = page.getByRole("region", { name: "Diff", exact: true });
  await expect(diff.getByRole("region", { name: "Places outside this diff" })).toContainText("README.md, line 14");
  await expect(diff.getByRole("note").first()).toContainText("Say what the shopper can do");
});

test("in the explorer a verdict's line has an address of its own, and going back returns", async ({
  page,
  journey,
}) => {
  await journey.explorer(`/runs/${RUN.six}/conversations/0`);
  const verdicts = page.getByRole("region", { name: "Verdicts of this conversation" });
  await verdicts.getByRole("link", { name: `${PAYMENT}:48` }).click();
  await expect(page.locator(":focus")).toContainText("Payment failed");
  await page.goBack();
  await expect(page.getByText("README.md still says 20 lines, so the rule does not hold.")).toBeVisible();
});

test("a turn chosen on a conversation's timeline is the one shown", async ({ page, journey }) => {
  await journey.explorer(`/runs/${RUN.six}/conversations/0`);
  const conversation = page.getByRole("region", { name: "Conversation", exact: true }).last();
  await expect(conversation).toContainText("Answer with the JSON the schema asks for");
  const chosen = conversation.getByRole("article").and(page.locator('[aria-current="true"]'));
  await expect(chosen).toHaveCount(0);
  await conversation.getByRole("button", { name: "claude-code turn, span" }).last().click();
  await expect(chosen).toHaveCount(1);
  await expect(chosen).toContainText("Answer with the JSON the schema asks for");
});

for (const width of [387, 772]) {
  test(`in a column of ${width} px a run fits, its diff one line that leads to the full run`, async ({
    page,
    journey,
  }) => {
    await journey.gallery(`view=run&id=${RUN.ten}&width=${width}&full=${encodeURIComponent("#the-full-run")}`);
    const run = page.getByRole("article", { name: "Run" });
    await expect(run.getByRole("region", { name: "Result" })).toContainText("10 of 14 failed");
    await expect(run.getByRole("region", { name: "Failures" }).getByRole("strong")).toHaveCount(10);
    await expect(run.getByRole("region", { name: "Diff", exact: true })).toHaveCount(0);
    for (const source of ["acme/shared-rules", "acme/storefront", "acme/docs"]) {
      await expect(run.getByRole("region", { name: "Rule set" }).getByText(source, { exact: true })).toBeVisible();
    }
    expect(await overflowing(page, run)).toEqual([]);
    await run.getByRole("link", { name: "Diff: 1 file, +8 −2" }).click();
    await expect(page).toHaveURL(/#the-full-run$/);
  });
}

test("a run lays itself out again as its width changes", async ({ page, journey }) => {
  await journey.gallery(`view=run&id=${RUN.six}&full=x`);
  const diff = page.getByRole("region", { name: "Diff", exact: true });
  const line = page.getByRole("link", { name: "Diff: 1 file, +8 −2" });
  await expect(diff).toBeVisible();
  await page.setViewportSize({ width: 700, height: 900 });
  await expect(diff).toHaveCount(0);
  await expect(line).toBeVisible();
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(diff).toBeVisible();
  await expect(line).toHaveCount(0);
});

test("a product may show three failures first, and the rest from a link in place", async ({ page, journey }) => {
  await journey.gallery(`view=run&id=${RUN.ten}&width=387&initial=3&full=x`);
  const failures = page.getByRole("region", { name: "Failures" });
  await expect(failures.getByRole("strong")).toHaveText(["rule_001", "rule_002", "rule_003"]);
  await failures.getByRole("button", { name: "Show the other 7 failed" }).click();
  await expect(failures.getByRole("strong")).toHaveCount(10);
});

for (const [id, rules, sources] of [
  [RUN.many, 113, 3],
  [RUN.dozen, 12, 3],
] as const) {
  test(`a run of ${rules} rules gives every source's version and counts before one is opened`, async ({
    page,
    journey,
  }) => {
    const document = workshopHistory().runs.find((run) => run.id === id);
    await journey.gallery(`view=run&id=${id}`);
    const section = page.getByRole("region", { name: "Rule set" });
    await expect(section.getByRole("group")).toHaveCount(sources);
    for (const source of document?.rule_set?.sources ?? []) {
      const held = document?.rule_set?.rules.filter((rule) => rule.source.id === source.id) ?? [];
      const line = section.getByRole("group").filter({ hasText: source.repository?.replace(/^[^/]+\//, "") ?? "" });
      await expect(line).toContainText(source.version ? `plugin v${source.version}` : `at ${source.ref?.slice(0, 7)}`);
      await expect(line).toContainText(`${held.length} rules`);
      const outcomes = document?.outcomes.filter((each) => held.some((rule) => rule.id === each.rule_id)) ?? [];
      expect(await countsIn(line.getByRole("list", { name: "Outcomes" }))).toEqual(
        OUTCOMES.map(([word, outcome]) => [outcomes.filter((each) => each.outcome === outcome).length, word] as const)
          .filter(([count]) => count > 0)
          .map(([count, word]) => `${count} ${word}`),
      );
    }
    await expect(section.getByText("rule_001")).toBeHidden();
  });
}

test("runs of several repositories narrow to one, reach past the first page and open", async ({ page, journey }) => {
  const recent = workshopHistory().runs.filter((run) => Date.parse(run.timestamp) > Date.parse("2026-04-07T15:00:00Z"));
  await journey.explorer("/runs");
  const table = page.getByRole("table", { name: "Runs, newest first" });
  await expect(table.getByRole("row")).toHaveCount(51);
  while (await page.getByRole("button", { name: "Show more" }).isVisible()) {
    const before = await table.getByRole("row").count();
    await page.getByRole("button", { name: "Show more" }).click();
    await expect.poll(() => table.getByRole("row").count()).toBeGreaterThan(before);
  }
  await expect(table.getByRole("row")).toHaveCount(recent.length + 1);
  for (const name of ["acme/storefront", "acme/billing", "acme/docs"]) {
    await expect(table.getByText(name, { exact: true }).first()).toBeVisible();
  }
  await page.getByRole("combobox", { name: "Repository" }).selectOption({ label: "acme/storefront" });
  const own = recent.filter((run) => run.repository?.endsWith("/storefront"));
  await expect(table.getByRole("row")).toHaveCount(own.length + 1);
  await expect(table.getByText("acme/docs")).toHaveCount(0);
  await table.getByRole("link", { name: "Today 10:12" }).click();
  await expect(page.getByRole("region", { name: "Result" })).toContainText("2 of 4 failed");
});

test.describe("over the committed example documents", () => {
  test.use({ history: "example" });

  test("each example run shows its own counts and what was not recorded", async ({ page, journey }) => {
    for (const file of ["history-run", "history-run.errored", "history-run.ignored", "history-run.skipped"] as const) {
      const document = example(file);
      await journey.gallery(`view=run&id=${document.id}`);
      expect(
        await countsIn(page.getByRole("region", { name: "Result" }).getByRole("list", { name: "Outcomes" })),
      ).toEqual(OUTCOMES.map(([word, outcome]) => `${document.counts[outcome]} ${word}`));
    }
    await journey.gallery(`view=run&id=${example("history-run.outcomes-only").id}`);
    await expect(page.getByText("An older llmlint recorded this run")).toBeVisible();
    await expect(page.getByText("Rule set not recorded")).toBeVisible();
    await journey.gallery(`view=run&id=${example("history-run.errored").id}`);
    await expect(page.getByText("The diff’s text was not kept.")).toBeVisible();
  });
});
