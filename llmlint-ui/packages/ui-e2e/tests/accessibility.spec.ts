import { AxeBuilder } from "@axe-core/playwright";
import { RULES, RUN } from "@llmlint/ui-fixtures";
import { expect, overflowing, test } from "../support/journey.ts";

const VIEWS = {
  overview: "",
  rules: "/rules",
  "one rule": `/rules/${encodeURIComponent(RULES.errors.id)}`,
  runs: "/runs",
  "one run": `/runs/${RUN.six}`,
  "one conversation": `/runs/${RUN.six}/conversations/0`,
  "test cases": "/cases",
  "one test case": "/cases/case/github.example.com%2Facme%2Fstorefront/icon_only_button",
  "suite runs": "/cases/suites",
  "one lint run": "/cases/suites/suite-newest/bare_failure_text",
  storage: "/storage",
};

for (const [name, address] of Object.entries(VIEWS)) {
  for (const theme of ["light", "dark"]) {
    test(`${name} passes an accessibility check in ${theme}`, async ({ page, journey }) => {
      await journey.explorer(address, `theme=${theme}`);
      await expect(page.getByRole("main").getByRole("status")).toHaveCount(0);
      await page.waitForLoadState("networkidle");
      // The transcript is @oneharness/ui's own to hold to this.
      // Axe takes the part to leave out as a CSS selector alone
      const { violations } = await new AxeBuilder({ page }).exclude(".llmlint-conversation").analyze();
      expect(
        violations.map(({ id, nodes }) => `${id}: ${nodes.map((node) => node.html.slice(0, 160)).join("\n")}`),
      ).toEqual([]);
    });
  }

  test(`${name} reads at phone width with no sideways scroll`, async ({ page, journey }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await journey.explorer(address);
    await expect(page.getByRole("main").getByRole("status")).toHaveCount(0);
    await page.waitForLoadState("networkidle");
    if (name === "one conversation") {
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
    } else expect(await overflowing(page, page.getByRole("main"))).toEqual([]);
  });

  test(`${name} is reached and worked by keyboard`, async ({ page, journey }) => {
    await journey.explorer(address);
    await expect(page.getByRole("main").getByRole("status")).toHaveCount(0);
    await page.waitForLoadState("networkidle");
    const wanted = await page.getByRole("main").evaluate((main) => {
      const controls = main.querySelectorAll("a[href], button:not(:disabled), select, input, summary");
      return [...controls].filter((control) => control.checkVisibility()).length;
    });
    await page.getByRole("button", { name: "Refresh" }).focus();
    let reached = 1;
    for (let presses = 0; presses < Math.min(wanted, 40) - 1; presses += 1) {
      await page.keyboard.press("Tab");
      // Every stop is a control a person can see, and shows that it is the one.
      const stop = await page.evaluate(() => {
        const at = document.activeElement;
        if (!at?.closest("main")) return "outside";
        const { outlineStyle, boxShadow } = getComputedStyle(at);
        return outlineStyle === "none" && boxShadow === "none"
          ? `no focus mark on ${at.outerHTML.slice(0, 120)}`
          : "ok";
      });
      expect(["ok", "outside"]).toContain(stop);
      if (stop === "ok") reached += 1;
    }
    expect(reached).toBeGreaterThanOrEqual(Math.min(wanted, 40) - 1);
  });
}

test("an explanation opens by pointer, tap and keyboard, and closes on Escape", async ({ page, journey }) => {
  await journey.explorer(`/runs/${RUN.six}`);
  const button = page.getByRole("button", { name: "How to record conversations" });
  const words = page.getByRole("tooltip");
  await button.hover();
  await expect(words).toContainText("ONEHARNESS_HISTORY");
  await page.mouse.move(0, 0);
  await expect(words).toHaveCount(0);
  await button.click();
  await expect(words).toBeVisible();
  await button.click();
  await expect(words).toHaveCount(0);
  await page.getByRole("heading", { level: 1 }).click();
  await button.focus();
  await expect(words).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(words).toHaveCount(0);
  await page.getByRole("button", { name: "What the outcomes mean" }).focus();
  await expect(words).toContainText("Not relevant: The judge found that the rule does not apply to this change.");
  await expect(words).toBeInViewport({ ratio: 1 });
});

test("a rule set's sources open by keyboard", async ({ page, journey }) => {
  await journey.gallery(`view=run&id=${RUN.dozen}`);
  await page.getByRole("button", { name: /^Rule set: 12 rules/ }).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("region", { name: "Rule set" })).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(
    page.getByRole("region", { name: "Rule set" }).getByRole("listitem").filter({ hasText: "rule_001" }),
  ).toBeVisible();
});
