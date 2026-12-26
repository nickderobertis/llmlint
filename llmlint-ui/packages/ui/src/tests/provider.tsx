import { createContext, type ReactNode, useContext, useMemo } from "react";
import type { HistoryConversation, HistoryDiff, HistoryRun, PruneQuery } from "../data/types.ts";
import type { Loaded, LoadedPages } from "../shared/questions.ts";
import { createSourceContext } from "../shared/source.tsx";
import { type UiSettings, UiSettingsProvider } from "../shared/ui.tsx";
import { gatherRuleCases, type RuleCase } from "./rule-cases-data.ts";
import type {
  CaseOfSuite,
  LlmlintTestDataSource,
  RuleExamplesDocument,
  TestAvailability,
  TestCase,
  TestCaseQuery,
  TestCases,
  TestEvaluations,
  TestEvaluationsQuery,
  TestLint,
  TestPageQuery,
  TestPrune,
  TestSuite,
  TestSuites,
  TestUsage,
} from "./types.ts";

const { Provider, useSource, useOptionalSource, useRefresh, useAsked } = createSourceContext<LlmlintTestDataSource>(
  "A test view needs its document, or an LlmlintTestDataProvider above it",
);

/** Something of llmlint-test's a view can lead to. */
export type TestTarget =
  | { view: "cases" }
  | { view: "case"; repository: string | null; name: string }
  | { view: "suites" }
  | { view: "suite"; suite: string }
  | { view: "lint-run"; suite: string; case: string; at?: { path: string; line: number }; part?: "diff" }
  | { view: "lint-conversation"; suite: string; case: string; index: number; rule?: string };

/** The address of a target; `undefined` where the product shows no such view. */
export type TestHrefFor = (target: TestTarget) => string | undefined;

const HrefContext = createContext<TestHrefFor>(() => undefined);

/** Where a target of llmlint-test's opens. */
export function useTestHref(): TestHrefFor {
  return useContext(HrefContext);
}

/** Props of {@link LlmlintTestDataProvider}. */
export interface LlmlintTestDataProviderProps extends UiSettings {
  source: LlmlintTestDataSource;
  /** Where test cases and suite runs open; without it their names are plain text. */
  testHrefFor?: TestHrefFor | undefined;
  /** Whether to ask again when a person comes back to the page. On by default; never a timer. */
  autoRefresh?: boolean;
  children?: ReactNode;
}

/** Holds a test data source, and how links are drawn, for every test hook and component below it. */
export function LlmlintTestDataProvider({
  source,
  testHrefFor,
  autoRefresh = true,
  renderLink,
  hrefFor,
  children,
}: LlmlintTestDataProviderProps): ReactNode {
  const outer = useTestHref();
  return (
    <Provider source={source} autoRefresh={autoRefresh}>
      <UiSettingsProvider renderLink={renderLink} hrefFor={hrefFor}>
        <HrefContext.Provider value={testHrefFor ?? outer}>{children}</HrefContext.Provider>
      </UiSettingsProvider>
    </Provider>
  );
}

/** The test data source the nearest {@link LlmlintTestDataProvider} holds. */
export const useLlmlintTestSource: () => LlmlintTestDataSource = useSource;

/** Asks every test question on screen again. */
export const useLlmlintTestRefresh: () => () => Promise<void> = useRefresh;

/** The examples a source of examples alone holds; `undefined` over any other, or none. */
export function useHeldExamples(): RuleExamplesDocument | undefined {
  return useOptionalSource()?.examples?.();
}

/** Whether llmlint-test is there to ask. */
export function useTestAvailability(): Loaded<TestAvailability> {
  return useAsked("availability", {}, (source, _, options) => source.availability(options));
}

/** A list of suite runs, newest first, and `more()` for its next page. `undefined` asks nothing, here and in every hook. */
export function useTestSuites(query: TestPageQuery | undefined): LoadedPages<TestSuites> {
  return useAsked("suites", query, (source, asked, options) => source.suites(asked, options));
}

/** One suite run with its cases. */
export function useTestSuite(id: string | undefined): Loaded<TestSuite> {
  const query = id === undefined ? undefined : { id };
  return useAsked("suite", query, (source, asked, options) => source.suite(asked, options), `suite ${id}`);
}

/** A list of cases, and `more()` for its next page. */
export function useTestCases(query: TestPageQuery | undefined): LoadedPages<TestCases> {
  return useAsked("cases", query, (source, asked, options) => source.cases(asked, options));
}

/** One case, and `more()` for its older runs. */
export function useTestCase(query: TestCaseQuery | undefined): LoadedPages<TestCase> {
  return useAsked(
    "case",
    query,
    (source, asked, options) => source.case(asked, options),
    `case ${query?.repository} ${query?.name}`,
  );
}

/** Every case that expects something of a rule, with what its newest run expected and was told. */
export function useRuleCases(rule: string | undefined): Loaded<{ cases: RuleCase[] }> {
  const query = rule === undefined ? undefined : { rule };
  return useAsked(
    "rule cases",
    query,
    (source, asked, { signal }) => gatherRuleCases(source, asked.rule, signal),
    `rule cases ${rule}`,
  );
}

/** Every time a test judged a rule, and `more()` for older ones. */
export function useTestEvaluations(query: TestEvaluationsQuery | undefined): LoadedPages<TestEvaluations> {
  return useAsked(
    "evaluations",
    query,
    (source, asked, options) => source.evaluations(asked, options),
    `evaluations ${query?.rule}`,
  );
}

const nameOf = (query: CaseOfSuite | undefined) => `${query?.suite} ${query?.case}`;

/** The disk llmlint-test's history takes. */
export function useTestUsage(enabled = true): Loaded<TestUsage> {
  return useAsked("test usage", enabled ? {} : undefined, (source, _, options) => source.usage(options));
}

/** Removes this machine's old suite runs, or with `apply` false only counts them; `undefined` where the source removes nothing. */
export function useTestPrune(): ((query: PruneQuery) => Promise<TestPrune>) | undefined {
  const source = useSource();
  return source.prune?.bind(source);
}

/** An answer about a lint run, its document as llmlint's own. */
export interface TestLintAnswer<Document> extends Omit<TestLint, "run" | "diff" | "conversation"> {
  document: Document | null;
}

/** llmlint-test passes llmlint's documents on as llmlint wrote them, typed as any object; the
 * version it reads is the one llmlint's own types describe. */
function documentOf<Document>(lint: Loaded<TestLint>, part: "run" | "diff" | "conversation") {
  const { data } = lint;
  return {
    ...lint,
    data: data && { ...data, document: data[part] as unknown as Document | null },
  };
}

/** The lint run behind a case. */
export function useTestRun(query: CaseOfSuite | undefined): Loaded<TestLintAnswer<HistoryRun>> {
  const asked = useAsked<CaseOfSuite, TestLint>(
    "lint run",
    query,
    (source, of, options) => source.run(of, options),
    `run ${nameOf(query)}`,
  );
  return useMemo(() => documentOf<HistoryRun>(asked, "run"), [asked]);
}

/** The diff that lint run judged. */
export function useTestDiff(query: CaseOfSuite | undefined): Loaded<TestLintAnswer<HistoryDiff>> {
  const asked = useAsked<CaseOfSuite, TestLint>(
    "lint diff",
    query,
    (source, of, options) => source.diff(of, options),
    `diff ${nameOf(query)}`,
  );
  return useMemo(() => documentOf<HistoryDiff>(asked, "diff"), [asked]);
}

/** One of that lint run's conversations. */
export function useTestConversation(
  query: (CaseOfSuite & { index: number }) | undefined,
): Loaded<TestLintAnswer<HistoryConversation>> {
  const asked = useAsked<CaseOfSuite & { index: number }, TestLint>(
    "lint conversation",
    query,
    (source, of, options) => source.conversation(of, options),
    `conversation ${nameOf(query)} ${query?.index}`,
  );
  return useMemo(() => documentOf<HistoryConversation>(asked, "conversation"), [asked]);
}
