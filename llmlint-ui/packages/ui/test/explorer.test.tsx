// The whole explorer drawn over the made-up histories, page by page. What a page looks like, and
// what needs a real browser to be true, are ui-e2e's; here each page says what its documents hold.
import { expect, test } from "bun:test";
import {
  caseKey,
  exampleHistory,
  type FixtureHistory,
  RULES,
  RUN,
  withSources,
  workshopHistory,
} from "@llmlint/ui-fixtures";
import { createHttpSource } from "../src/data/index.ts";
import { LlmlintExplorer } from "../src/explorer/index.ts";
import { createHttpTestSource, testParts } from "../src/tests/index.ts";
import { RunConversation } from "../src/transcript/index.ts";
import { choose, follow, happen, press, render, settle, words } from "./render.tsx";
import { answering } from "./server.ts";

const quick = (history: FixtureHistory): FixtureHistory => ({
  ...history,
  // The runs of the large diff and of many pages say nothing more here, and take long to draw.
  runs: history.runs.filter((run) => run.id !== RUN.big && !/^run-paged-(?!1$|2$)/.test(run.id)),
});

async function explore(address: string, history = quick(workshopHistory())) {
  const { fetch, asked } = answering(history);
  window.location.hash = address;
  const page = await render(
    <LlmlintExplorer
      source={createHttpSource({ baseUrl: "/api/", fetch })}
      tests={testParts(createHttpTestSource({ baseUrl: "/api", fetch }))}
      renderConversation={(props) => <RunConversation {...props} />}
    />,
  );
  await settle(20);
  return { page, asked, history };
}

test("the overview leads to a rule, and the rule to a run and its conversation", async () => {
  const { page } = await explore("");
  expect(words(page)).toContain("acme/storefront");
  await follow(page, "errors_name_next_action");
  expect(words(page)).toContain(RULES.errors.description);
  expect(words(page)).toContain("Passing case");
  await follow(page, "Rules");
  await follow(page, "Overview");
  await follow(page, "errors_name_next_action");
  await press(page, "Show the other 2 test cases");
  expect(words(page)).toContain("refusal_without_places");
  await press(page, "Wording of Jul 1");
  expect(words(page.querySelector("blockquote"))).toBe("An error says what went wrong.");
  await follow(page, "Run");
  expect(words(page)).toContain("2 of 4 failed");
  await follow(page, "Conversation");
  expect(words(page)).toContain("The conversation is gone: its record was removed.");
  await follow(page, "src/checkout/payment.tsx:87");
  expect(document.activeElement?.textContent).toContain("<RetryIcon />");
});

test("the rules narrow by words, and the runs by repository, dates and source", async () => {
  const history = withSources(quick(workshopHistory()));
  const { page, asked } = await explore("/rules", history);
  expect(words(page)).toContain("page_states_audience");
  await press(page, "Show more");
  expect(words(page)).toContain("money_is_exact");
  await choose(page, "Repository", "github.example.com/acme/handbook");
  expect(page.querySelectorAll("tbody tr")).toHaveLength(1);
  await follow(page, "Runs");
  await choose(page, "Repository", "github.example.com/acme/billing");
  await choose(page, "Dates", "all");
  await choose(page, "Source", "build-server");
  expect(asked.at(-1)?.path).toBe(
    "/runs?repository=github.example.com%2Facme%2Fbilling&discovered_by=build-server&since=1970-01-01T00%3A00%3A00Z",
  );
  expect(words(page)).toContain("laptop-archive, a source of llmlint’s runs, is unavailable");
});

test("a rule's history narrows, and its tests' stands in its place", async () => {
  const { page, asked } = await explore(`/rules/${encodeURIComponent(RULES.errors.id)}`);
  await choose(page, "Outcome", "pass");
  await choose(page, "Repository", "github.example.com/acme/billing");
  await choose(page, "Dates", "30");
  expect(page.querySelectorAll('table[aria-label^="History"] tbody tr')).toHaveLength(2);
  await happen(() => page.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click());
  expect(page.querySelector('table[aria-label^="History"]')).toBeNull();
  await choose(page, "Test case", "yes");
  await choose(page, "Dates", "all");
  expect(words(page)).toContain("advice_over_lines");
  expect(asked.at(-1)?.path).toMatch(/^\/tests\/evaluations\?rule=.*&as_expected=yes/);
});

test("the test cases lead to a case, its lint run and its conversation", async () => {
  const { page } = await explore("/cases");
  await choose(page, "Newest run", "no");
  expect(page.querySelectorAll("tbody tr")).toHaveLength(4);
  await choose(page, "Repository", "github.example.com/acme/storefront");
  await follow(page, "icon_only_button");
  expect(words(page)).toContain("llmlint pointed here on Jun 21, in an earlier run");
  await choose(page, "Dates", "7");
  expect(page.querySelectorAll('table[aria-label^="Runs of this case"] tbody tr')).toHaveLength(1);
  expect(words(page)).toContain("Expected fail, at line 13; said pass, so it named no line");
  await follow(page, "Lint run of icon_only_button");
  expect(words(page)).toContain("Rule set: 2 rules from 1 source");
  await follow(page, "Conversation");
  expect(words(page)).toContain("README.md still says 20 lines");
  await follow(page, "← Lint run of icon_only_button");
  await follow(page, "Its suite run");
  expect(words(page)).toContain("4 of 8 cases as expected");
  await follow(page, "← Suite runs");
  await choose(page, "Dates", "all");
  await choose(page, "Repository", "github.example.com/acme/billing");
  expect(words(page)).toContain("1 of 1 as expected");
});

test("the storage of each tool is removed on its own", async () => {
  const { page, history } = await explore("/storage");
  const before = history.runs.length;
  await press(page, "Remove old suite runs");
  await choose(page, "Older than", "90");
  await press(page, "Remove 18 llmlint-test suite runs");
  expect(history.tests?.suites).toHaveLength(14);
  expect(history.runs).toHaveLength(before);
  await press(page, "Remove old runs");
  await choose(page, "In", "github.example.com/acme/docs");
  await press(page, "Cancel");
  expect(history.runs).toHaveLength(before);
  await press(page, "Refresh");
  expect(words(page)).toContain("14 suite runs");
});

test("an address of nothing the explorer has opens its first view", async () => {
  for (const address of ["/nothing", "/%E0%A4%A", ""]) {
    const { page } = await explore(address);
    expect(words(page.querySelector("h1"))).toBe("Overview");
  }
});

test("a lint run and its parts that cannot be read say why", async () => {
  const history = exampleHistory();
  const suite = "/cases/suites/20260706T101500Z-a1b2c";
  const { page } = await explore(`${suite}/${encodeURIComponent("declined card message loses its advice")}`, history);
  expect(words(page)).toContain("Reading its lint run needs llmlint 0.5.0 or later.");
  await explore(`/cases/suites/20260706T112005Z-b2c3d/${encodeURIComponent("refund taken as text")}`, history);
  expect(words(document.body)).toContain("This case ended before llmlint judged it, so it has no lint run.");
  await explore(`/cases/suites/20260706T112005Z-b2c3d/${encodeURIComponent("card fee held as a float")}`, history);
  expect(words(document.body)).toContain("The lint run’s record was removed, so its lint run is gone.");
});

test("where links cannot be made the overview says why, and what would make them", async () => {
  const { page, asked } = await explore("", { ...quick(workshopHistory()), links: "unavailable" });
  expect(words(page)).toContain("onevcs is too old to make links. Links need onevcs 0.41.0 or later, and 0.30.0 is");
  expect(asked.filter(({ path }) => path === "/links")).toHaveLength(1);
  await follow(page, "Runs");
  await follow(page, "Rules");
  expect(words(page)).not.toContain("Nothing here links");
});

test("other sources' space stands apart, and a removal that is refused says so", async () => {
  const history = withSources(quick(workshopHistory()));
  const { page } = await explore("/storage", history);
  expect(words(page.querySelector('[aria-label="Other sources of llmlint"]'))).toBe(
    "build-server 20.5 KBlaptop-archive 12.3 KB",
  );
  await press(page, "Remove old suite runs");
  // It goes while the dialog is open, as llmlint-test's removal by another hand would leave it.
  history.tests = undefined;
  await press(page, "Remove 14 llmlint-test suite runs");
  expect(words(page)).toContain("llmlint-test is not there to ask");
  await happen(() => page.querySelector("dialog")?.dispatchEvent(new Event("cancel", { cancelable: true })));
  expect(page.querySelector("dialog")).toBeNull();
});

test("a lint run whose diff or itself is out of reach names the source that holds it", async () => {
  const history = quick(workshopHistory());
  const { tests } = history;
  const suite = tests?.suites.find((each) => each.id === "suite-newest");
  if (!tests || !suite) throw new Error("the workshop holds suite runs");
  suite.discovered_by = "archive";
  const lint = tests.lint[caseKey(suite.id, "bare_failure_text")];
  tests.lint[caseKey(suite.id, "bare_failure_text")] = lint?.run ? { run: lint.run } : {};
  tests.lint[caseKey(suite.id, "names_the_way_on")] = { unavailable: "unreachable" };
  const { page } = await explore(`/cases/suites/${suite.id}/bare_failure_text`, history);
  expect(words(page)).toContain("1 of 2 failed");
  expect(words(page)).toContain("The diff’s text is gone: its record was removed.");
  const { page: other } = await explore(`/cases/suites/${suite.id}/names_the_way_on`, history);
  expect(words(other)).toContain("The lint run is held by the source archive, which cannot be reached now.");
  await follow(other, "Its suite run");
  expect(words(other)).toContain("From archive");
});

test("a product may keep the address its own way, and draw every link itself", async () => {
  const { fetch } = answering(quick(workshopHistory()));
  let at = "/runs";
  let changed: () => void = () => undefined;
  const page = await render(
    <LlmlintExplorer
      source={createHttpSource({ baseUrl: "/api", fetch })}
      address={{
        read: () => at,
        subscribe: (on) => {
          changed = on;
          return () => undefined;
        },
        href: (path) => `/tools/llmlint${path}`,
      }}
      renderLink={({ href, children }) => (
        <a href={href} data-own="">
          {children}
        </a>
      )}
    />,
  );
  const links = [...page.querySelectorAll("a")];
  expect(links.every((link) => link.dataset.own === "")).toBe(true);
  const run = links.find((link) => link.getAttribute("href")?.startsWith("/tools/llmlint/runs/"));
  await happen(() => {
    at = run?.getAttribute("href")?.replace("/tools/llmlint", "") ?? "";
    changed();
  });
  expect(words(page)).toContain("2 of 4 failed");
  // Without a way to draw a conversation, none is offered.
  expect(words(page)).not.toContain("Conversation 1");
  expect([...page.querySelectorAll("a")].some((link) => link.href.includes("conversations"))).toBe(false);
});
