import type {
  Agent,
  Conversation,
  Counts,
  DiffFacts,
  DiffFile,
  Discovery,
  Evaluation,
  HistoryConversation,
  HistoryDiff,
  HistoryList,
  HistoryOverview,
  HistoryPrune,
  HistoryRule,
  HistoryRules,
  HistoryRun,
  HistoryUsage,
  Outcome,
  RecentEvaluation,
  RepositoryOverview,
  RuleDefinition,
  RuleOutcome,
  RuleRow,
  RuleSet,
  RuleVersion,
  RunRow,
  Source,
  Violation,
} from "@llmlint/sdk";
import type { AskOptions } from "../shared/questions.ts";

export type {
  Agent,
  Conversation,
  Counts,
  DiffFacts,
  DiffFile,
  Discovery,
  Evaluation,
  HistoryConversation,
  HistoryDiff,
  HistoryList,
  HistoryOverview,
  HistoryPrune,
  HistoryRule,
  HistoryRules,
  HistoryRun,
  HistoryUsage,
  Outcome,
  RecentEvaluation,
  RepositoryOverview,
  RuleDefinition,
  RuleOutcome,
  RuleRow,
  RuleSet,
  RuleVersion,
  RunRow,
  Source,
  Violation,
};

/** Which dates a question covers. With neither, llmlint covers the last 90 days. */
export interface DatesQuery {
  /** The first moment, as RFC 3339. */
  since?: string | undefined;
  until?: string | undefined;
}

/** What an answer is narrowed to, each filter being the one of that name on the command line. */
export interface FilterQuery extends DatesQuery {
  /** A repository, as `host/owner/name`. */
  repository?: string | undefined;
  /** `local`, or the name of the discovery plugin runs came through. */
  discovered_by?: string | undefined;
}

/** A page of a list. */
export interface PageQuery extends FilterQuery {
  /** The id of the file that declares a rule. */
  source?: string | undefined;
  /** A rule's id. */
  rule?: string | undefined;
  outcome?: Outcome | undefined;
  /** Labels, each as `name=value`. */
  label?: readonly string[] | undefined;
  session?: string | undefined;
  search?: string | undefined;
  sort?: string | undefined;
  cursor?: string | undefined;
  limit?: number | undefined;
}

/** One rule's history. */
export interface RuleQuery extends FilterQuery {
  /** The rule's id. */
  id: string;
  outcome?: Outcome | undefined;
  cursor?: string | undefined;
  limit?: number | undefined;
}

/** Which runs to remove, and whether to: without `apply` they are only counted. */
export interface PruneQuery {
  /** Remove runs from before this moment. */
  before?: string | undefined;
  /** Keep this many of the newest. */
  keep?: number | undefined;
  repository?: string | undefined;
  apply: boolean;
}

/** Whether links can be made, and what would make them where not. */
export interface Links {
  state: "ready" | "pending" | "unavailable";
  /** Why not. */
  reason: string | null;
  /** The onevcs version found. */
  found: string | null;
  /** The onevcs version needed. */
  needs: string | null;
}

/** Answers llmlint's questions: a server, a static document or a product's own. */
export interface LlmlintDataSource {
  overview(query: FilterQuery, options?: AskOptions<HistoryOverview>): Promise<HistoryOverview>;
  runs(query: PageQuery, options?: AskOptions<HistoryList>): Promise<HistoryList>;
  run(query: { id: string }, options?: AskOptions<HistoryRun>): Promise<HistoryRun>;
  diff(query: { run: string }, options?: AskOptions<HistoryDiff>): Promise<HistoryDiff>;
  rules(query: PageQuery, options?: AskOptions<HistoryRules>): Promise<HistoryRules>;
  rule(query: RuleQuery, options?: AskOptions<HistoryRule>): Promise<HistoryRule>;
  usage(options?: AskOptions<HistoryUsage>): Promise<HistoryUsage>;
  conversation(
    query: { run: string; index: number },
    options?: AskOptions<HistoryConversation>,
  ): Promise<HistoryConversation>;
  /** Absent where nothing can be removed. */
  prune?(query: PruneQuery): Promise<HistoryPrune>;
  /** Absent where an answer always holds the links there are. */
  links?(options?: AskOptions): Promise<Links>;
  /** The rule set this source holds, where it is one rule set's. */
  ruleSet?(): RuleSet;
}
