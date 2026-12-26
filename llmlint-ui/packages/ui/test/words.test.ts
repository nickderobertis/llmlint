// The words for what a case expected and what llmlint said, over each way the two can stand.
import { expect, test } from "bun:test";
import { caseRun, expects, place, RULES, violation } from "@llmlint/ui-fixtures";
import {
  caseMarks,
  earlierNaming,
  expectationsByRule,
  expectedText,
  namedNowhere,
  saidText,
} from "../src/tests/expected.ts";
import type { Expectation } from "../src/tests/index.ts";

const { errors, money } = RULES;
const at = place("src/a.ts", 30);
const said = (expectations: Expectation[]) =>
  expectationsByRule(expectations).map((each) => `${expectedText(each)}; ${saidText(each)}`);

test("a fail is at its lines, a pass about them, and neither names what it was not told", () => {
  const cases: [Expectation[], string][] = [
    [expects(errors, "fail", { at, said: "fail", cited: [at] }), "Expected fail, at line 30; said fail, at line 30"],
    [
      expects(errors, "fail", { at, placed: false, said: "fail", cited: [place("src/a.ts", 4, 6), place("b.ts", 2)] }),
      "Expected fail, at line 30; said fail, at lines 4–6 of src/a.ts and line 2 of b.ts",
    ],
    [
      expects(errors, "fail", {
        said: "fail",
        violations: [violation("src/a.ts", 7, "", 9), violation("b.ts", 1, "")],
      }),
      "Expected fail; said fail, at lines 7–9 of src/a.ts and line 1 of b.ts",
    ],
    [expects(errors, "fail", { said: "fail" }), "Expected fail; said fail, naming no line"],
    [expects(errors, "fail", { at, said: "pass" }), "Expected fail, at line 30; said pass, so it named no line"],
    [expects(errors, "pass", { at, said: "pass" }), "Expected pass, about line 30; said pass, about line 30"],
    [
      expects(errors, "pass", { at, placed: false, said: "pass" }),
      "Expected pass, about line 30; said pass, about something else",
    ],
    [expects(errors, "pass", { said: "pass" }), "Expected pass; said pass"],
    [expects(errors, "pass", { said: null }), "Expected pass; llmlint did not judge it"],
    [
      expects(errors, "fail", { at: place("src/a.ts", 15, 15, "", "before"), said: "pass" }),
      "Expected fail, at removed line 15; said pass, so it named no line",
    ],
  ];
  for (const [expectations, words] of cases) expect(said(expectations)).toEqual([words]);
});

test("a case about relevance says so, and one with an undecided place claims nothing of it", () => {
  const [result] = expects(errors, "pass", { said: "pass" });
  if (!result) throw new Error("a verdict is an expectation");
  const { rule, rationale, violations } = result;
  const common = { rule, met: true, rationale, violations, reason: null, cited: [] };
  expect(said([{ ...common, kind: "relevant", expected: false, actual: "not_relevant" }])).toEqual([
    "Expected not relevant; said not relevant",
  ]);
  expect(said([{ ...common, kind: "relevant", expected: true, actual: "pass" }])).toEqual([
    "Expected relevant; said pass",
  ]);
  expect(said([{ ...common, kind: "rationale", expected: "why", actual: "pass" }])).toEqual([
    "Expected no verdict; said pass",
  ]);
  expect(said([result, { ...common, kind: "at", expected: at, actual: "pass", met: null }])).toEqual([
    "Expected pass, about line 30; said pass",
  ]);
});

test("the marks of a case about two rules each name their own, an earlier run's its date", () => {
  const run = caseRun("two", [
    ...expects(errors, "fail", {
      at,
      rationale: "No way on.",
      said: "fail",
      cited: [at],
      violations: [violation("src/a.ts", 30, "Say more.")],
    }),
    ...expects(money, "pass", { at, said: "pass" }),
  ]);
  const earlier = caseRun(
    "two",
    expects(errors, "fail", { at, placed: false, said: "fail", why: "Elsewhere.", cited: [place("src/a.ts", 2)] }),
  );
  const found = earlierNaming([
    { ...run, timestamp: "2026-07-05T00:00:00Z" },
    { ...caseRun("two", expects(errors, "fail", { said: "pass" })), timestamp: "2026-07-04T00:00:00Z" },
    { ...earlier, timestamp: "2026-07-01T12:00:00Z" },
  ]);
  const of = (rule: string) =>
    earlierNaming(
      [run, earlier].map((each) => ({ ...each, timestamp: "2026-07-01T12:00:00Z" })),
      rule,
    );
  expect(of(errors.id)?.run.expectations).toEqual(earlier.expectations);
  expect(of(money.id)).toBeUndefined();
  expect(caseMarks(run, found).map(({ tone, title, note }) => [tone, title, note])).toEqual([
    ["accent", "The case says errors_name_next_action fails here", "No way on."],
    ["accent", "The case says money_is_exact passes on this", ""],
    ["fail", "llmlint pointed here for errors_name_next_action", "Say more."],
    ["past", "llmlint pointed here for errors_name_next_action on Jul 1, in an earlier run", "Elsewhere."],
  ]);
  expect(caseMarks(run, undefined, money.id)).toHaveLength(1);
  expect(namedNowhere(run)).toBe(false);
  expect(namedNowhere(caseRun("wrong", expects(errors, "fail", { said: "pass" })))).toBe(true);
});
