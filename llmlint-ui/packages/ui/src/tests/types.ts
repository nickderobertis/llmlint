import type {
  CaseConversation,
  CaseRow,
  CaseRun,
  CaseRunInSuite,
  Discovery,
  Example,
  Expectation,
  Place,
  RuleExamples as RuleExamplesDocument,
  RuleRef,
  SuiteRow,
  TestCase,
  TestCases,
  TestEvaluation,
  TestEvaluations,
  TestLint,
  TestPrune,
  TestSuite,
  TestSuites,
  TestUsage,
  Verdict,
} from "@llmlint/test-sdk/types";
import type { DatesQuery, PruneQuery } from "../data/types.ts";
import type { AskOptions } from "../shared/questions.ts";

export type {
  CaseConversation,
  CaseRow,
  CaseRun,
  CaseRunInSuite,
  Discovery as TestDiscovery,
  Example,
  Expectation,
  Place,
  RuleExamplesDocument,
  RuleRef,
  SuiteRow,
  TestCase,
  TestCases,
  TestEvaluation,
  TestEvaluations,
  TestLint,
  TestPrune,
  TestSuite,
  TestSuites,
  TestUsage,
  Verdict,
};

/** Whether llmlint-test is there to ask. */
export interface TestAvailability {
  /** `unreadable` is a version whose documents this library cannot read. */
  state: "available" | "absent" | "unreadable";
  /** The version found. */
  version: string | null;
  /** The version needed, where another is. */
  needs: string | null;
}

/** What an answer is narrowed to, each filter being the one of that name on the command line. */
export interface TestFilterQuery extends DatesQuery {
  /** A repository, as `host/owner/name`. */
  repository?: string | undefined;
  /** `local`, or the name of the discovery plugin suite runs came through. */
  discovered_by?: string | undefined;
  cursor?: string | undefined;
  limit?: number | undefined;
}

/** A page of suite runs or of cases. */
export interface TestPageQuery extends TestFilterQuery {
  /** A rule's id. */
  rule?: string | undefined;
  status?: string | undefined;
  as_expected?: "yes" | "no" | undefined;
  search?: string | undefined;
  sort?: string | undefined;
}

/** One case, with a page of its runs. */
export interface TestCaseQuery extends TestFilterQuery {
  name: string;
}

/** Every time a test judged one rule. */
export interface TestEvaluationsQuery extends TestFilterQuery {
  /** The rule's id. */
  rule: string;
  /** Only what a case expected, or only what it did not. */
  as_expected?: "yes" | "no" | undefined;
}

/** One case of one suite run. */
export interface CaseOfSuite {
  /** The suite run's id. */
  suite: string;
  /** The case's name. */
  case: string;
}

/** Answers llmlint-test's questions: a server, a static document or a product's own. */
export interface LlmlintTestDataSource {
  /** Asked before anything else, which is asked only where llmlint-test is `available`. */
  availability(options?: AskOptions<TestAvailability>): Promise<TestAvailability>;
  suites(query: TestPageQuery, options?: AskOptions<TestSuites>): Promise<TestSuites>;
  suite(query: { id: string }, options?: AskOptions<TestSuite>): Promise<TestSuite>;
  cases(query: TestPageQuery, options?: AskOptions<TestCases>): Promise<TestCases>;
  case(query: TestCaseQuery, options?: AskOptions<TestCase>): Promise<TestCase>;
  evaluations(query: TestEvaluationsQuery, options?: AskOptions<TestEvaluations>): Promise<TestEvaluations>;
  /** The lint run behind a case. */
  run(query: CaseOfSuite, options?: AskOptions<TestLint>): Promise<TestLint>;
  diff(query: CaseOfSuite, options?: AskOptions<TestLint>): Promise<TestLint>;
  conversation(query: CaseOfSuite & { index: number }, options?: AskOptions<TestLint>): Promise<TestLint>;
  usage(options?: AskOptions<TestUsage>): Promise<TestUsage>;
  /** Absent where nothing can be removed. */
  prune?(query: PruneQuery): Promise<TestPrune>;
  /** The examples this source holds, where it is a document of them. */
  examples?(): RuleExamplesDocument;
}
