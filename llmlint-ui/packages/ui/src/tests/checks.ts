import type { Position, RecentCase, RepositoryTestUsage } from "@llmlint/test-sdk";
import {
  conversationCheck,
  counts,
  diffCheck,
  discovered,
  discovery,
  outcome,
  runCheck,
  source,
  versions,
  violations,
} from "../data/checks.ts";
import { type Check, flag, isRecord, list, maybe, named, number, object, oneOf, text } from "../shared/check.ts";
import type {
  CaseConversation,
  CaseRow,
  CaseRun,
  CaseRunInSuite,
  Expectation,
  Place,
  RuleRef,
  SuiteRow,
  TestAvailability,
  TestCase,
  TestCases,
  TestEvaluation,
  TestEvaluations,
  TestLint,
  TestPrune,
  TestSuite,
  TestSuites,
  TestUsage,
} from "./types.ts";

const version = oneOf(1);

const rule: Check<RuleRef> = object<RuleRef>({
  id: maybe(text),
  name: text,
  source: maybe(source),
  url: maybe(text),
});

const end: Check<Position> = object<Position>({ line: number, column: maybe(number) });

const place: Check<Place> = object<Place>({
  path: text,
  start: end,
  end,
  side: oneOf("after", "before"),
  text,
});

const verdict = oneOf("pass", "fail");

/** What each kind of expectation expects. */
const EXPECTED: { readonly [Kind in Expectation["kind"]]: Check<Extract<Expectation, { kind: Kind }>["expected"]> } = {
  result: verdict,
  relevant: flag,
  rationale: text,
  at: place,
};

const expected = object<Omit<Expectation, "expected">>({
  rule,
  kind: oneOf("result", "relevant", "rationale", "at"),
  met: maybe(flag),
  actual: maybe(outcome),
  rationale: maybe(text),
  violations,
  reason: maybe(text),
  cited: list(place),
});

const expectation: Check<Expectation> = (value, at) => {
  const wrong = expected(value, at);
  if (wrong || !isRecord(value)) return wrong ?? at;
  const check = Object.entries<Check<unknown>>(EXPECTED).find(([kind]) => kind === value.kind)?.[1];
  return check?.(value.expected, `${at}.expected`);
};

const commit = {
  name: text,
  subject: maybe(text),
  commit: text,
  base: maybe(text),
  pull_request: maybe(number),
  url: maybe(text),
};

const runMembers = {
  ...commit,
  status: text,
  reason: maybe(text),
  passed: flag,
  seconds: number,
  lint_run: maybe(text),
  conversations: list(
    object<CaseConversation>({ index: number, rules: list(text), state: oneOf("recorded", "not-recorded") }),
  ),
  expectations: list(expectation),
};

const caseMembers = {
  ...commit,
  repository: maybe(text),
  rules: list(rule),
  status: text,
  passed: flag,
  last_run: text,
  recent: list(object<RecentCase>({ suite: text, timestamp: text, status: text, passed: flag })),
};

const suiteMembers = {
  id: text,
  started: text,
  finished: maybe(text),
  repository: maybe(text),
  directory: maybe(text),
  tool_version: text,
  llmlint_version: maybe(text),
  harness_labels: named(text),
  case_count: number,
  passed_count: number,
  discovered_by: text,
};

const page = { schema_version: version, discovery, next_cursor: maybe(text), total: number };

export const availabilityCheck: Check<TestAvailability> = object<TestAvailability>({
  state: oneOf("available", "absent", "unreadable"),
  version: maybe(text),
  needs: maybe(text),
});

export const suitesCheck: Check<TestSuites> = object<TestSuites>({
  ...page,
  rows: list(object<SuiteRow>(suiteMembers)),
});

export const suiteCheck: Check<TestSuite> = object<TestSuite>({
  schema_version: version,
  ...suiteMembers,
  cases: list(object<CaseRun>(runMembers)),
});

export const casesCheck: Check<TestCases> = object<TestCases>({ ...page, rows: list(object<CaseRow>(caseMembers)) });

export const caseCheck: Check<TestCase> = object<TestCase>({
  ...page,
  ...caseMembers,
  runs: list(object<CaseRunInSuite>({ ...runMembers, suite: text, timestamp: text })),
});

export const evaluationsCheck: Check<TestEvaluations> = object<TestEvaluations>({
  ...page,
  rule,
  versions,
  counts,
  evaluations: list(
    object<TestEvaluation>({
      suite: text,
      case: text,
      timestamp: text,
      repository: maybe(text),
      commit: text,
      url: maybe(text),
      files: list(text),
      outcome,
      rationale: maybe(text),
      violations,
      definition_digest: maybe(text),
    }),
  ),
});

/** A document of llmlint's, held to llmlint's own check though this tool's schema calls it any object. */
const llmlints =
  (check: (value: unknown, at: string) => string | undefined): Check<{ [name: string]: unknown }> =>
  (value, at) =>
    check(value, at);

export const lintCheck: Check<TestLint> = object<TestLint>({
  schema_version: version,
  suite: text,
  case: text,
  what: oneOf("run", "diff", "conversation"),
  run: maybe(llmlints(runCheck)),
  diff: maybe(llmlints(diffCheck)),
  conversation: maybe(llmlints(conversationCheck)),
  unavailable: maybe(oneOf("no-lint-run", "missing", "older-llmlint", "unreachable")),
  needs: maybe(text),
});

export const usageCheck: Check<TestUsage> = object<TestUsage>({
  schema_version: version,
  directory: text,
  bytes: number,
  suites: number,
  lint_bytes: number,
  oldest: maybe(text),
  newest: maybe(text),
  repositories: list(object<RepositoryTestUsage>({ repository: maybe(text), suites: number, bytes: number })),
  discovered,
});

export const pruneCheck: Check<TestPrune> = object<TestPrune>({
  schema_version: version,
  suites: number,
  runs: number,
  bytes: number,
  applied: flag,
});
