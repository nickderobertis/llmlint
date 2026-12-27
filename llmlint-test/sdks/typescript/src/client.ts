import type {
  RuleExamples,
  TestCase,
  TestCases,
  TestEvaluations,
  TestLint,
  TestPrune,
  TestRefresh,
  TestSuite,
  TestSuites,
  TestUsage,
} from "./generated/documents.ts";
import { asking, ProgramError, type Question } from "./generated/program.ts";
import { SCHEMAS } from "./generated/schemas.ts";
import type {
  RuleExamplesOptions,
  Settings,
  TestCaseOptions,
  TestCasesOptions,
  TestEvaluationsOptions,
  TestPruneOptions,
  TestRefreshOptions,
  TestRunOptions,
  TestSuitesOptions,
} from "./questions.ts";

/** Why llmlint-test gave no answer: its own message, and the code it exited with. */
export class LlmlintTestError extends ProgramError {}

const ask = asking({
  name: "llmlint-test",
  variable: "LLMLINT_TEST_BIN",
  package: "@llmlint/test",
  beside: import.meta.url,
  schemas: SCHEMAS,
  refusal: LlmlintTestError,
});

/** A question about past suite runs, whose `dir` and `discovery` have no flag of their own. */
type Asked<Options> = Question<Omit<Options, "dir" | "discovery">>;

/** Asks about past suite runs. What has a name of its own here is set last, and so wins over the same in `set`. */
function askHistory<Document>(
  question: Asked<never>,
  { dir, discovery, set = [], ...options }: Settings = {},
  operands: readonly (string | number)[] = [],
): Promise<Document> {
  const named = Object.entries({ dir, discovery }).flatMap(([name, value]) =>
    value === undefined ? [] : [`history.${name}=${JSON.stringify(value)}`],
  );
  const spelled = { ...options, set: [set, named].flat() };
  return ask(question, spelled, operands);
}

const SETTINGS = { set: true, refresh: true } as const;
const CASES = {
  repository: true,
  status: true,
  as_expected: true,
  since: true,
  until: true,
  discovered_by: true,
} as const;
const PAGE = { cursor: true, limit: true, sort: true } as const;

const EXAMPLES: Question<Omit<RuleExamplesOptions, "cases">> = {
  command: ["examples"],
  document: "rule-examples",
  options: { set: true, cwd: true, config: true, rule: true },
};
/** The verdicts a suite's cases expect, as examples of their rules. Refused where a case has none to give, naming it. */
export const ruleExamples = ({ cases = [], ...options }: RuleExamplesOptions = {}): Promise<RuleExamples> =>
  ask(EXAMPLES, options, [cases].flat());

const SUITES: Asked<TestSuitesOptions> = {
  command: ["history", "suites"],
  document: "test-suites",
  options: { ...SETTINGS, ...CASES, ...PAGE, rule: true, search: true },
};
/** A page of suite runs. */
export const testSuites = (options?: TestSuitesOptions): Promise<TestSuites> => askHistory(SUITES, options);

const SUITE: Asked<Settings> = { command: ["history", "suite"], document: "test-suite", options: SETTINGS };
/** One suite run, with every case it ran. */
export const testSuite = (suite: string, options?: Settings): Promise<TestSuite> => askHistory(SUITE, options, [suite]);

const ALL_CASES: Asked<TestCasesOptions> = {
  command: ["history", "cases"],
  document: "test-cases",
  options: { ...SETTINGS, ...CASES, ...PAGE, rule: true, search: true },
};
/** A page of cases, by how each one's newest run went. */
export const testCases = (options?: TestCasesOptions): Promise<TestCases> => askHistory(ALL_CASES, options);

const CASE: Asked<TestCaseOptions> = {
  command: ["history", "case"],
  document: "test-case",
  options: { ...SETTINGS, ...CASES, ...PAGE },
};
/** One case and its runs. */
export const testCase = (name: string, options?: TestCaseOptions): Promise<TestCase> =>
  askHistory(CASE, options, [name]);

const EVALUATIONS: Asked<TestEvaluationsOptions> = {
  command: ["history", "evaluations"],
  document: "test-evaluations",
  options: { ...SETTINGS, ...CASES, ...PAGE, rule: true, search: true },
};
/** Every time a test judged one rule. */
export const testEvaluations = (options: TestEvaluationsOptions): Promise<TestEvaluations> =>
  askHistory(EVALUATIONS, options);

const RUN: Asked<TestRunOptions> = {
  command: ["history", "run"],
  document: "test-lint",
  options: { ...SETTINGS, session: true },
};
/** The lint run behind a case of a suite run, or the one a judge's `session` belongs to. */
export function testRun(suite: string, name: string, options?: Settings): Promise<TestLint>;
export function testRun(options: TestRunOptions): Promise<TestLint>;
export function testRun(of: string | TestRunOptions, name?: string, options?: Settings): Promise<TestLint> {
  if (typeof of !== "string") return askHistory(RUN, of);
  return askHistory(RUN, options, name === undefined ? [of] : [of, name]);
}

const DIFF: Asked<Settings> = { command: ["history", "diff"], document: "test-lint", options: SETTINGS };
/** The change a case's lint run judged, with its text. */
export const testDiff = (suite: string, name: string, options?: Settings): Promise<TestLint> =>
  askHistory(DIFF, options, [suite, name]);

const CONVERSATION: Asked<Settings> = {
  command: ["history", "conversation"],
  document: "test-lint",
  options: SETTINGS,
};
/** The whole transcript behind a verdict: conversation `index` of a case's lint run, as its oneharness records. */
export const testConversation = (suite: string, name: string, index: number, options?: Settings): Promise<TestLint> =>
  askHistory(CONVERSATION, options, [suite, name, index]);

const REFRESH: Asked<TestRefreshOptions> = {
  command: ["history", "refresh"],
  document: "test-refresh",
  options: { ...SETTINGS, discovered_by: true },
};
/** Ask every discovery plugin, or one, for what is new, and say where each stands. */
export const testRefresh = (options?: TestRefreshOptions): Promise<TestRefresh> => askHistory(REFRESH, options);

const USAGE: Asked<Settings> = { command: ["history", "usage"], document: "test-usage", options: SETTINGS };
/** How much disk suite runs take, and whose they are. */
export const testUsage = (options?: Settings): Promise<TestUsage> => askHistory(USAGE, options);

const PRUNE: Asked<TestPruneOptions> = {
  command: ["history", "prune"],
  document: "test-prune",
  options: { ...SETTINGS, before: true, keep: true, suite: true, repository: true, yes: true },
};
/** Remove suite runs of this machine and their lint runs, or without `yes` count what that would remove. */
export const testPrune = (options: TestPruneOptions): Promise<TestPrune> => askHistory(PRUNE, options);
