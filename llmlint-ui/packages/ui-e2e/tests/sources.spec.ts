import { RULES, RUN } from "@llmlint/ui-fixtures";
import type { Page } from "@playwright/test";
import { expect, test } from "../support/journey.ts";

const rule = `/rules/${encodeURIComponent(RULES.errors.id)}`;
const PAGES = ["", "/rules", rule, "/runs", `/runs/${RUN.six}`, "/cases", "/cases/suites/suite-newest", "/storage"];

const settled = (page: Page) => expect(page.getByRole("main").getByRole("status")).toHaveCount(0);

test("with this machine's history alone no view speaks of sources", async ({ page, journey }) => {
  for (const address of PAGES) {
    await journey.explorer(address);
    await settled(page);
    const main = page.getByRole("main");
    await expect(main.getByRole("combobox", { name: "Source" })).toHaveCount(0);
    await expect(main.getByText(/This machine|a source of|Other sources/)).toHaveCount(0);
  }
});

test.describe("with other sources registered", () => {
  test.use({ history: "sources" });

  test("each run and suite run names its own, and lists narrow to one", async ({ page, journey }) => {
    await journey.explorer("/runs");
    const rows = page.getByRole("row").filter({ has: page.getByRole("cell") });
    await expect(rows.nth(0)).toContainText("This machine");
    await expect(rows.nth(1)).toContainText("build-server");
    await expect(rows.nth(3)).toContainText("laptop-archive");
    await page.getByRole("combobox", { name: "Source" }).selectOption("build-server");
    await expect(rows.filter({ hasText: "This machine" })).toHaveCount(0);
    await expect(rows.first()).toContainText("build-server");
    await rows.first().getByRole("link").first().click();
    await expect(page.getByRole("article", { name: "Run" })).toContainText("From build-server");

    await journey.explorer("/cases/suites");
    const suites = page.getByRole("list", { name: "Suite runs, newest first" }).getByRole("listitem");
    await expect(suites.nth(0)).toContainText("This machine");
    await expect(suites.nth(1)).toContainText("test-archive");
    await page.getByRole("combobox", { name: "Source" }).selectOption("test-archive");
    await expect(suites.filter({ hasText: "This machine" })).toHaveCount(0);
    await suites.first().getByRole("link").click();
    await expect(page.getByRole("article", { name: "Suite run" })).toContainText("From test-archive");
  });

  test("an unavailable one is named with why and when, by its own tool's views, beside what they have", async ({
    page,
    journey,
  }) => {
    const lost =
      "laptop-archive, a source of llmlint’s runs, is unavailable: it is not signed in, and the variable " +
      "LAPTOP_ARCHIVE_ACCOUNT is not set. It was last reached Jul 3 18:00.";
    for (const address of ["", "/rules", rule, "/runs"]) {
      await journey.explorer(address);
      const notices = page.getByRole("list", { name: "Sources of llmlint’s runs" });
      await expect(notices).toContainText(lost);
      await expect(notices).toContainText("build-server has more of llmlint’s runs to fetch.");
      await expect(notices).not.toContainText("test-archive");
      await expect(page.getByRole("table").first()).toBeVisible();
    }
    for (const address of ["/cases", "/cases/suites"]) {
      await journey.explorer(address);
      const notices = page.getByRole("list", { name: "Sources of llmlint-test’s suite runs" });
      await expect(notices).toContainText(
        "test-archive, a source of llmlint-test’s suite runs, is unavailable: it is rate limited, and asks to be left alone for 10 min. It was never reached.",
      );
      await expect(notices).not.toContainText("laptop-archive");
    }
  });

  test("the storage view gives other sources' space apart and offers no removal of theirs", async ({
    page,
    journey,
  }) => {
    await journey.explorer("/storage");
    const llmlint = page.getByRole("region", { name: "llmlint storage" });
    await expect(llmlint.getByRole("list", { name: "Other sources of llmlint" }).getByRole("listitem")).toHaveText([
      "build-server 20.5 KB",
      "laptop-archive 12.3 KB",
    ]);
    await expect(llmlint).toContainText("They are only read, so nothing of theirs can be removed.");
    await expect(llmlint.getByRole("button")).toHaveText(["Remove old runs"]);
    await llmlint.getByRole("button", { name: "Remove old runs" }).click();
    const local = journey.server.history.runs.filter((run) => run.discovered_by === "local");
    const old = local.filter((run) => Date.parse(run.timestamp) < Date.parse("2026-06-06T15:00:00Z"));
    await expect(page.getByRole("dialog")).toContainText(`Remove ${old.length} of llmlint’s runs?`);
    await expect(page.getByRole("dialog")).toContainText(`${local.length - old.length} of llmlint’s runs stay.`);
  });

  test("a diff and a conversation out of reach name the source that holds them", async ({ page, journey }) => {
    const run = journey.server.history.runs.find((each) => each.discovered_by === "laptop-archive" && each.diff);
    journey.server.intercept = ({ path }) => {
      const route = path.split("?")[0];
      if (route !== "/diff" && route !== "/conversation") return undefined;
      const lost = { schema_version: 1, run: run?.id, unavailable: "unreachable" };
      const body =
        route === "/diff"
          ? { ...lost, diff: run?.diff, patch: null }
          : { ...lost, index: 0, conversation: run?.conversations[0], records: null };
      return { status: 200, headers: { "content-type": "application/json" }, body: JSON.stringify(body) };
    };
    await journey.explorer(`/runs/${run?.id}`);
    await expect(
      page.getByText("The diff’s text is held by the source laptop-archive, which cannot be reached now."),
    ).toBeVisible();
    await journey.explorer(`/runs/${run?.id}/conversations/0`);
    await expect(
      page.getByText("The conversation is held by the source laptop-archive, which cannot be reached now."),
    ).toBeVisible();
  });
});

test.describe("addresses of another kind", () => {
  test.use({
    change: {
      to: (history) => ({
        ...history,
        runs: history.runs.map((run) => ({
          ...run,
          diff: run.diff && {
            ...run.diff,
            head_url: "javascript:alert(1)",
            compare_url: "file:///etc/passwd",
          },
        })),
      }),
    },
  });
  test("a javascript: or file: address is no link", async ({ page, journey }) => {
    await journey.explorer("/runs");
    await expect(page.getByRole("table")).toContainText("70bd500");
    await expect(page.getByRole("link", { name: /^Commit/ })).toHaveCount(0);
    const addresses = await page
      .getByRole("link")
      .evaluateAll((links) => links.map((link) => link.getAttribute("href")));
    expect(addresses.filter((address) => /^(javascript|file):/.test(address ?? ""))).toEqual([]);
  });
});
