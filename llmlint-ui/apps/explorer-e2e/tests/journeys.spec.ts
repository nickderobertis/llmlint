import type { HistoryDiff, HistoryList, HistoryRules } from "@llmlint/sdk/types";
import type { TestCases, TestEvaluations } from "@llmlint/test-sdk";
import type { Page } from "@playwright/test";
import { casePage, expect, heading, RULE, rowsOf, rulePage, tabs, test } from "../support/journey.ts";

const SHOP = "https://github.com/acme/shop";
const transcript = (page: Page) => page.getByRole("region", { name: "Conversation", exact: true }).first();

test("from the overview to a failing rule, its run, the diff, the conversation and out to the code", async ({
  page,
  journey,
}) => {
  await journey.open();
  const { commits } = journey.machine.about;
  const repository = (name: string) => rowsOf(page, "Repositories").filter({ hasText: name }).getByRole("cell");
  await expect(repository("acme/shop")).toHaveText(["acme/shop", "2", "5", "2", /^Today/]);
  await expect(repository("acme/billing")).toHaveText(["acme/billing", "1", "4", "1", /^Today/]);
  await expect(repository("acme/shared-rules")).toHaveText(["acme/shared-rules", "1", "3", "None", /^Today/]);

  // Its failing rule: when it was judged, and on what.
  await page.getByRole("region", { name: "Rules that failed most" }).getByRole("link", { name: "errors_say" }).click();
  await expect(page.getByRole("region", { name: "The rule" })).toContainText("An error says what went wrong");
  const failed = rowsOf(page, "History, newest first").filter({ hasText: "Failed" });
  await expect(failed).toHaveCount(1);
  await expect(failed).toContainText("acme/shop");
  await expect(failed).toContainText("Today");
  await expect(failed).toContainText("1 file, +6 −2");
  await expect(failed.getByRole("link", { name: /^Commit/ })).toHaveAttribute(
    "href",
    `${SHOP}/commit/${commits.parse}`,
  );
  // Defined in another repository than the one it failed in.
  await expect(
    page.getByRole("region", { name: "The rule" }).getByRole("link", { name: /rules\/shared.yml:3/ }),
  ).toHaveAttribute(
    "href",
    /^https:\/\/github\.com\/acme\/shared-rules\/blob\/[0-9a-f]{40}\/rules\/shared\.yml\?.*#L3$/,
  );

  await failed.getByRole("link", { name: "Run", exact: true }).click();
  const run = page.getByRole("article", { name: "Run" });
  await expect(run).toContainText("2 of 2 failed");
  await expect(run.getByRole("link", { name: /the whole change/ })).toHaveAttribute(
    "href",
    `${SHOP}/compare/${commits.start}...${commits.parse}`,
  );
  const diff = run.getByRole("region", { name: "src/total.rs" });
  await expect(diff).toContainText('text.parse().map_err(|_| "bad".to_string())');
  await expect(diff.getByRole("note").filter({ hasText: "errors_say" })).toContainText("Say what is wrong");
  const { patch } = await journey.machine.llmlint<HistoryDiff>("diff", journey.machine.about.runs.failing);
  for (const line of (patch ?? "").split("\n").filter((text) => /^[-+][^-+]/.test(text))) {
    await expect(diff).toContainText(line.slice(1).trim());
  }

  const failure = run.getByRole("region", { name: "Failures" }).getByRole("listitem").filter({ hasText: "errors_say" });
  await failure.getByRole("link", { name: "Conversation" }).click();
  await expect(transcript(page)).toContainText("judged 3 rules");
  await expect(transcript(page)).toContainText("Evaluate each rule against the target files");
  await expect(transcript(page)).toContainText("The error is the one word `bad`.");
});

test("a conversation's named line leads to that line of the diff, and back returns to it", async ({
  page,
  journey,
}) => {
  await journey.open(`/runs/${journey.machine.about.runs.failing}/conversations/0`);
  await expect(transcript(page)).toContainText("Evaluate each rule");
  const verdicts = page.getByRole("region", { name: "Verdicts of this conversation" });
  await verdicts.getByRole("link", { name: "src/total.rs:6" }).click();
  const line = page
    .getByRole("article", { name: "Run" })
    .getByRole("region", { name: "src/total.rs" })
    .getByText('text.parse().map_err(|_| "bad".to_string())');
  await expect(line).toBeInViewport();
  await expect(page).toHaveURL(/file=src%2Ftotal\.rs&line=6/);
  await page.goBack();
  await expect(transcript(page)).toContainText("Evaluate each rule");
});

test("the rules page lists every rule declared once, and its lists narrow as the commands do", async ({
  page,
  journey,
}) => {
  await journey.open("/rules");
  const { machine } = journey;
  const names = async (...args: string[]) => {
    const { rows } = await machine.llmlint<HistoryRules>("rules", ...args);
    return rows.map(({ definition }) => definition.name).sort();
  };
  const all = [
    "buttons_have_labels",
    "docs_hold",
    "errors_say",
    // Two rules of two repositories, which share a name.
    "money_is_exact",
    "money_is_exact",
    "never_selected",
  ];
  expect(await names()).toEqual(all);
  const shown = async () => (await rowsOf(page).getByRole("link", { name: /^\w+$/ }).allTextContents()).sort();
  await expect(rowsOf(page)).toHaveCount(all.length);
  expect(await shown()).toEqual(all);
  await expect(rowsOf(page).filter({ hasText: "never_selected" })).toContainText("None judged");
  for (const row of await rowsOf(page).all())
    await expect(row.getByRole("link", { name: /definition/ })).toHaveCount(1);

  const search = page.getByRole("searchbox", { name: "Search rules" });
  await search.fill("CENT");
  await expect(rowsOf(page)).toHaveCount(2);
  expect(await shown()).toEqual(await names("--search", "CENT"));
  await search.fill("");
  await page.getByRole("combobox", { name: "Repository" }).selectOption({ label: "acme/billing" });
  await expect(rowsOf(page)).toHaveCount(4);
  expect(await shown()).toEqual(await names("--repository", "github.com/acme/billing"));

  await tabs(page)
    .filter({ hasText: /^Runs$/ })
    .click();
  await expect(heading(page)).toHaveText("Runs");
  await expect(rowsOf(page)).toHaveCount(4);
  await page.getByRole("combobox", { name: "Repository" }).selectOption({ label: "acme/shop" });
  const runs = await machine.llmlint<HistoryList>("runs", "--repository", "github.com/acme/shop");
  await expect(rowsOf(page)).toHaveCount(runs.rows.length);
  const addresses = rowsOf(page).getByRole("link", { name: /^Today/ });
  for (const [at, { id }] of runs.rows.entries()) {
    await expect(addresses.nth(at)).toHaveAttribute("href", `#/runs/${id}`);
  }

  await tabs(page).filter({ hasText: "Test cases" }).click();
  await expect(heading(page)).toHaveText("Test cases");
  await expect(rowsOf(page)).toHaveCount(4);
  const cases = async (...args: string[]) =>
    (await machine.llmlintTest<TestCases>("cases", ...args)).rows.map(({ name }) => name);
  const listed = (all: string[]) => all.map((name) => new RegExp(`^${name}`));
  await expect(rowsOf(page)).toHaveText(listed(await cases()));
  await page.getByRole("combobox", { name: "Newest run" }).selectOption({ label: "Not as expected" });
  await expect(rowsOf(page)).toHaveText(listed(await cases("--as-expected", "no")));
  await page.getByRole("combobox", { name: "Newest run" }).selectOption({ label: "Every result" });
  await page.getByRole("searchbox", { name: "Search test cases" }).fill("word");
  await expect(rowsOf(page)).toHaveText(listed(await cases("--search", "word")));
});

test("a rule stands with one passing and one failing case, the rest behind a link, its history apart from tests", async ({
  page,
  journey,
}) => {
  await journey.open(rulePage());
  const cases = page.getByRole("region", { name: "Test cases" }).getByRole("article");
  await expect(cases).toHaveCount(2);
  const passing = cases.filter({ hasText: "names_the_text" });
  await expect(passing.getByRole("note")).toContainText("The case says the rule passes on this");
  await expect(passing).toContainText("Expected pass, about line 6");
  const failing = cases.filter({ hasText: "bare_word" });
  await expect(failing.getByRole("note").first()).toContainText("The case says the rule fails here");
  await expect(failing.getByRole("note").first()).toContainText("the word alone tells nobody what to give");
  await expect(failing.getByRole("note").last()).toContainText("llmlint pointed here");
  await failing.getByRole("button", { name: "Whole diff" }).click();
  await expect(failing).toContainText("cents.iter().map(|c| *c as f64).sum()");

  await page.getByRole("button", { name: "Show the other 1 test case" }).click();
  await expect(cases).toHaveCount(3);
  await expect(cases.filter({ hasText: "floats_say_nothing" })).toContainText("Expected pass; said pass");

  // Four real runs, and none of the four times a test judged it.
  await expect(rowsOf(page, "History, newest first")).toHaveCount(4);
  await page.getByRole("checkbox", { name: "Test runs" }).check();
  const tests = rowsOf(page, "Test runs of this rule, newest first");
  const { evaluations } = await journey.machine.llmlintTest<TestEvaluations>("evaluations", "--rule", RULE);
  expect(evaluations).toHaveLength(4);
  await expect(tests).toHaveCount(4);
  for (const [at, evaluation] of evaluations.entries()) {
    await expect(tests.nth(at)).toContainText(evaluation.case);
    await expect(tests.nth(at)).toContainText(evaluation.rationale ?? "");
  }
  await expect(page.getByRole("table", { name: "History, newest first" })).toHaveCount(0);
  await page.getByRole("combobox", { name: "Test case" }).selectOption({ label: "Not as expected" });
  await expect(tests).toHaveCount(0);
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("two executions of one suite are listed apart, each with its cases, lint runs and conversations", async ({
  page,
  journey,
}) => {
  await journey.open("/cases/suites");
  const suites = page.getByRole("list", { name: "Suite runs, newest first" }).getByRole("link");
  await expect(suites).toHaveText([/3 of 3/, /1 of 2/]);
  const suite = page.getByRole("article", { name: "Suite run" });
  await expect(suite.getByRole("row").filter({ hasText: "names_the_text" })).toContainText("Expected pass");
  await suites.nth(1).click();
  await expect(suite).toContainText("1 of 2 cases as expected");
  await expect(suite).not.toContainText("names_the_text");

  // One that ended before llmlint ran says why, here and on its own page.
  const reason = "the commit's change shows no file named src/other.rs after it";
  const early = suite.getByRole("row", { name: /^no_such_place/ });
  await expect(early).toContainText("refused");
  await expect(suite.getByRole("row", { name: /^Ended before llmlint judged/ })).toContainText(reason);
  await expect(early.getByRole("link", { name: /Lint run/ })).toHaveCount(0);
  await early.getByRole("link", { name: "no_such_place" }).click();
  await expect(page.getByRole("article", { name: "Test case no_such_place" })).toContainText(reason);

  await page.goBack();
  const linted = suite.getByRole("row").filter({ hasText: "bare_word" });
  await expect(linted).toContainText("said fail, at line 6");
  await linted.getByRole("link", { name: /Lint run/ }).click();
  const run = page.getByRole("article", { name: "Run" });
  await expect(run).toContainText("1 of 1 failed");
  await expect(run.getByRole("region", { name: "src/total.rs" })).toContainText("Say what is wrong and what to give.");
  await run.getByRole("link", { name: "Conversation" }).first().click();
  await expect(transcript(page)).toContainText("Evaluate each rule against the target files");
});

test("one case has its runs, its commit and its diff marked where it says and where llmlint pointed", async ({
  page,
  journey,
}) => {
  await journey.open(casePage("bare_word"));
  const shown = page.getByRole("article", { name: "Test case bare_word" });
  await expect(shown.getByRole("link", { name: /^Commit/ })).toHaveAttribute(
    "href",
    `${SHOP}/commit/${journey.machine.about.commits.parse}`,
  );
  await expect(shown.getByRole("note")).toHaveText([/The case says the rule fails here/, /llmlint pointed here/]);
  await expect(rowsOf(page, "Runs of this case, newest first")).toHaveCount(2);
});
