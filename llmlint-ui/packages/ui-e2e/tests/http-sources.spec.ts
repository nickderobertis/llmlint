// The packed package's two HTTP sources, asked from Node every question with every filter it takes,
// against a server that answers the app's routes alone and refuses any filter a route does not take.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import type { PageQuery } from "@llmlint/ui/data";
import type { TestPageQuery } from "@llmlint/ui/tests";
import { createAnswers, NOW, RULES, RUN, repo, serveHistory, workshopHistory } from "@llmlint/ui-fixtures";
import { expect, test } from "@playwright/test";
import { BARE, runAside } from "../support/consumer.ts";

/** Every filter of a query, so that one added to its type is one this test has to send, and the
 * server, which refuses any it does not know, has to take. */
type Every<Query> = { [Name in keyof Query]-?: NonNullable<Query[Name]> };

const list: Every<PageQuery> = {
  repository: repo("storefront"),
  discovered_by: "local",
  source: RULES.errors.source.id,
  rule: RULES.errors.id,
  outcome: "fail",
  label: ["branch=a", "team=b"],
  session: "5d0c1a52",
  search: "error",
  since: "2026-01-01T00:00:00Z",
  until: NOW,
  sort: "newest",
  cursor: "after-0",
  limit: 5,
};
const tests: Every<TestPageQuery> = {
  repository: repo("storefront"),
  discovered_by: "local",
  rule: RULES.errors.id,
  status: "passed",
  as_expected: "yes",
  search: "a",
  since: "2026-01-01T00:00:00Z",
  until: NOW,
  sort: "newest",
  cursor: "after-0",
  limit: 5,
};
const { repository, discovered_by, since, until } = list;
const one = { suite: "suite-newest", case: "bare_failure_text" };
const QUESTIONS = [
  ["createHttpSource", "overview", { repository, discovered_by, since, until }, "/overview"],
  ["createHttpSource", "runs", list, "/runs"],
  ["createHttpSource", "run", { id: RUN.six }, "/run"],
  ["createHttpSource", "diff", { run: RUN.six }, "/diff"],
  ["createHttpSource", "rules", list, "/rules"],
  ["createHttpSource", "rule", { id: RULES.errors.id, ...{ ...list, rule: undefined } }, "/rule"],
  ["createHttpSource", "usage", undefined, "/usage"],
  ["createHttpSource", "conversation", { run: RUN.six, index: 0 }, "/conversation"],
  ["createHttpSource", "links", undefined, "/links"],
  ["createHttpTestSource", "availability", undefined, "/tests"],
  ["createHttpTestSource", "suites", tests, "/tests/suites"],
  ["createHttpTestSource", "suite", { id: "suite-newest" }, "/tests/suite"],
  ["createHttpTestSource", "cases", tests, "/tests/cases"],
  ["createHttpTestSource", "case", { ...tests, name: "bare_failure_text" }, "/tests/case"],
  // llmlint: ignore[e2e_not_mocked] this suite is the library's, packed for any server, and is held apart from the crate; llmlint-ui-api and llmlint-ui-explorer-e2e ask the real server for this route
  ["createHttpTestSource", "evaluations", tests, "/tests/evaluations"],
  ["createHttpTestSource", "run", one, "/tests/run"],
  ["createHttpTestSource", "diff", one, "/tests/diff"],
  ["createHttpTestSource", "conversation", { ...one, index: 0 }, "/tests/conversation"],
  ["createHttpTestSource", "usage", undefined, "/tests/usage"],
] as const;

/** The parameters a question's filters are sent as. */
function parametersOf(query: object | undefined): [string, string][] {
  return Object.entries(query ?? {}).flatMap(([name, value]) =>
    value === undefined ? [] : [value].flat().map((each): [string, string] => [name, String(each)]),
  );
}

test("every question and filter reaches its route, and its document comes back as the server gave it", async () => {
  const server = await serveHistory(workshopHistory());
  try {
    writeFileSync(
      join(BARE, "ask.mjs"),
      `import { createHttpSource } from "@llmlint/ui/data";
import { createHttpTestSource } from "@llmlint/ui/tests";
const make = { createHttpSource, createHttpTestSource };
const answers = [];
for (const [source, question, query] of ${JSON.stringify(QUESTIONS)}) {
  const asked = make[source]({ baseUrl: "${server.api}" });
  answers.push(query ? await asked[question](query) : await asked[question]());
}
console.log(JSON.stringify(answers));`,
    );
    const answers = JSON.parse(await runAside("node", ["ask.mjs"], BARE));
    const asked = server.asked.map(({ method, path }) => ({ method, url: new URL(path, server.url) }));
    expect(asked).toHaveLength(QUESTIONS.length);
    const answer = createAnswers(workshopHistory());
    for (const [index, [, question, query, route]] of QUESTIONS.entries()) {
      const { method, url } = asked[index] ?? {};
      if (!url) throw new Error(`${question} asked nothing`);
      expect([method, url.pathname], question).toEqual(["GET", route]);
      expect([...url.searchParams].sort(), question).toEqual(parametersOf(query).sort());
      const given = answer({ method: "GET", path: `${url.pathname}${url.search}`, body: undefined });
      expect(given.status, `${question}: ${given.body}`).toBe(200);
      expect(answers[index], question).toEqual(JSON.parse(given.body));
    }
  } finally {
    await server.close();
  }
});
