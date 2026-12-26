import type { ReactNode } from "react";
import type { Loaded, LoadedPages } from "../shared/questions.ts";
import { createSourceContext } from "../shared/source.tsx";
import { type UiSettings, UiSettingsProvider } from "../shared/ui.tsx";
import type {
  FilterQuery,
  HistoryConversation,
  HistoryDiff,
  HistoryList,
  HistoryOverview,
  HistoryPrune,
  HistoryRule,
  HistoryRules,
  HistoryRun,
  HistoryUsage,
  Links,
  LlmlintDataSource,
  PageQuery,
  PruneQuery,
  RuleQuery,
  RuleSet,
} from "./types.ts";

const { Provider, useSource, useOptionalSource, useRefresh, useAsked } = createSourceContext<LlmlintDataSource>(
  "An llmlint view needs its document, or an LlmlintDataProvider above it",
);

/** Props of {@link LlmlintDataProvider}. */
export interface LlmlintDataProviderProps extends UiSettings {
  source: LlmlintDataSource;
  /** Whether to ask again when a person comes back to the page. On by default; never a timer. */
  autoRefresh?: boolean;
  children?: ReactNode;
}

/** Holds a data source, and how links are drawn, for every llmlint hook and component below it. */
export function LlmlintDataProvider({
  source,
  autoRefresh = true,
  renderLink,
  hrefFor,
  children,
}: LlmlintDataProviderProps): ReactNode {
  return (
    <Provider source={source} autoRefresh={autoRefresh}>
      <UiSettingsProvider renderLink={renderLink} hrefFor={hrefFor}>
        {children}
      </UiSettingsProvider>
    </Provider>
  );
}

/** The data source the nearest {@link LlmlintDataProvider} holds. */
export const useLlmlintSource: () => LlmlintDataSource = useSource;

/** Asks everything on screen again. */
export const useLlmlintRefresh: () => () => Promise<void> = useRefresh;

/** The rule set a source of one rule set holds; `undefined` over any other, or none. */
export function useRuleSet(): RuleSet | undefined {
  return useOptionalSource()?.ruleSet?.();
}

/** Every repository and what they add up to. `undefined` asks nothing, here and in every hook. */
export function useOverview(query: FilterQuery | undefined): Loaded<HistoryOverview> {
  return useAsked("overview", query, (source, asked, options) => source.overview(asked, options));
}

/** A list of runs, newest first, and `more()` for its next page. */
export function useRuns(query: PageQuery | undefined): LoadedPages<HistoryList> {
  return useAsked("runs", query, (source, asked, options) => source.runs(asked, options));
}

/** One run. */
export function useRun(id: string | undefined): Loaded<HistoryRun> {
  const query = id === undefined ? undefined : { id };
  return useAsked("run", query, (source, asked, options) => source.run(asked, options), `run ${id}`);
}

/** One run's diff. */
export function useRunDiff(run: string | undefined): Loaded<HistoryDiff> {
  const query = run === undefined ? undefined : { run };
  return useAsked("diff", query, (source, asked, options) => source.diff(asked, options), `diff ${run}`);
}

/** A list of rules with how each has fared, and `more()` for its next page. */
export function useRules(query: PageQuery | undefined): LoadedPages<HistoryRules> {
  return useAsked("rules", query, (source, asked, options) => source.rules(asked, options));
}

/** One rule's history, and `more()` for its older evaluations. */
export function useRuleHistory(query: RuleQuery | undefined): LoadedPages<HistoryRule> {
  return useAsked("rule", query, (source, asked, options) => source.rule(asked, options), `rule ${query?.id}`);
}

/** The disk llmlint's history takes. */
export function useUsage(enabled = true): Loaded<HistoryUsage> {
  return useAsked("usage", enabled ? {} : undefined, (source, _, options) => source.usage(options));
}

/** One of a run's conversations, by its place among them. */
export function useConversation(query: { run: string; index: number } | undefined): Loaded<HistoryConversation> {
  return useAsked(
    "conversation",
    query,
    (source, asked, options) => source.conversation(asked, options),
    `conversation ${query?.run} ${query?.index}`,
  );
}

/** Whether links can be made; asks only while `enabled`, and answers nothing over a source with no such question. */
export function useLinks(enabled = true): Loaded<Links> {
  const source = useOptionalSource();
  return useAsked("links", enabled && source?.links ? {} : undefined, (asked, _, options: { signal?: AbortSignal }) => {
    if (!asked.links) return Promise.reject(new Error("this source makes no links"));
    return asked.links(options);
  });
}

/** Removes this machine's old runs, or with `apply` false only counts them; `undefined` where the source removes nothing. */
export function usePrune(): ((query: PruneQuery) => Promise<HistoryPrune>) | undefined {
  const source = useSource();
  return source.prune?.bind(source);
}
