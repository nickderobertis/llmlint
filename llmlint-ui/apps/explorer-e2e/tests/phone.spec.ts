import type { Page } from "@playwright/test";
import { casePage, expect, rulePage, tabs, test } from "../support/journey.ts";

/** Whether the page is wider than the phone. */
const sideways = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1);

test("a rule, its failing run, the diff and the conversation by touch", async ({ page, journey }) => {
  await journey.open();
  await page.getByRole("region", { name: "Rules that failed most" }).getByRole("link", { name: "errors_say" }).tap();
  await expect(page.getByRole("region", { name: "The rule" })).toContainText("An error says what went wrong");
  expect(await sideways(page)).toBe(false);
  const failed = page.getByRole("region", { name: "History" }).getByRole("row").filter({ hasText: "Failed" });
  await failed.getByRole("link", { name: "Run", exact: true }).tap();
  const run = page.getByRole("article", { name: "Run" });
  await expect(run).toContainText("2 of 2 failed");
  expect(await sideways(page)).toBe(false);
  await run.getByRole("region", { name: "Failures" }).getByRole("link", { name: "src/total.rs:6" }).tap();
  await expect(run.getByText('text.parse().map_err(|_| "bad".to_string())')).toBeInViewport();
  await run.getByRole("region", { name: "Failures" }).getByRole("link", { name: "Conversation" }).first().tap();
  await expect(page.getByText("Evaluate each rule against the target files")).toBeVisible();
  expect(await sideways(page)).toBe(false);
});

test("the cases, a suite run and the storage by touch", async ({ page, journey }) => {
  await journey.open(casePage("bare_word"));
  await expect(page.getByRole("article", { name: "Test case bare_word" })).toBeVisible();
  await page.getByRole("link", { name: "Suite runs" }).tap();
  await page.getByRole("list", { name: "Suite runs, newest first" }).getByRole("link").first().tap();
  await expect(page.getByRole("article", { name: "Suite run" })).toContainText("3 of 3 cases as expected");
  expect(await sideways(page)).toBe(false);
  await tabs(page).filter({ hasText: "Storage" }).tap();
  await page.getByRole("button", { name: "Remove old runs" }).tap();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).tap();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(await sideways(page)).toBe(false);
});

test("a search and a choice by touch", async ({ page, journey }) => {
  await journey.open("/rules");
  await page.getByRole("searchbox", { name: "Search rules" }).tap();
  await page.keyboard.type("cent");
  await expect(page.getByRole("link", { name: "money_is_exact" })).toHaveCount(2);
  await expect(page.getByRole("link", { name: "errors_say" })).toHaveCount(0);
  await journey.goto(rulePage());
  await page.getByRole("checkbox", { name: "Test runs" }).tap();
  await expect(page.getByRole("table", { name: "Test runs of this rule, newest first" })).toBeVisible();
  expect(await sideways(page)).toBe(false);
});
