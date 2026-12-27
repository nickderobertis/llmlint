import type {
  HistoryConversation,
  HistoryDiff,
  HistoryList,
  HistoryOverview,
  HistoryPrune,
  HistoryRefresh,
  HistoryRule,
  HistoryRules,
  HistoryRun,
  HistoryUsage,
  RuleSet,
} from "./generated/documents.ts";
import { asking, ProgramError, type Question } from "./generated/program.ts";
import { SCHEMAS } from "./generated/schemas.ts";
import type { Settings } from "./generated/settings.ts";
import type {
  HistoryOverviewOptions,
  HistoryPruneOptions,
  HistoryRefreshOptions,
  HistoryRuleOptions,
  HistoryRulesOptions,
  HistoryRunsOptions,
  RuleSetOptions,
} from "./questions.ts";

/** Why llmlint gave no answer: its own message, and the code it exited with. */
export class LlmlintError extends ProgramError {}

const ask = asking({
  name: "llmlint",
  variable: "LLMLINT_BIN",
  package: "@llmlint/cli",
  beside: import.meta.url,
  schemas: SCHEMAS,
  refusal: LlmlintError,
});

const SETTINGS = { cwd: true, dir: true, discovery: true, refresh: true } as const;
const RUNS = {
  repository: true,
  label: true,
  session: true,
  search: true,
  since: true,
  until: true,
  discovered_by: true,
} as const;
const EVALUATIONS = { source: true, rule: true, outcome: true } as const;
const PAGE = { cursor: true, limit: true } as const;

const RULE_SET: Question<RuleSetOptions> = {
  command: ["rules", "--all"],
  document: "rule-set",
  options: { cwd: true, dir: true, config: true },
};
/** Every rule the configs in force in a directory declare, judged yet or not. */
export const ruleSet = (options?: RuleSetOptions): Promise<RuleSet> => ask(RULE_SET, options);

const OVERVIEW: Question<HistoryOverviewOptions> = {
  command: ["history", "overview"],
  document: "history-overview",
  options: { ...SETTINGS, ...RUNS, ...EVALUATIONS },
};
/** Every repository recorded, and what its runs add up to. */
export const historyOverview = (options?: HistoryOverviewOptions): Promise<HistoryOverview> => ask(OVERVIEW, options);

const LIST: Question<HistoryRunsOptions> = {
  command: ["history", "runs"],
  document: "history-list",
  options: { ...SETTINGS, ...RUNS, ...EVALUATIONS, ...PAGE, sort: true },
};
/** A page of runs. */
export const historyRuns = (options?: HistoryRunsOptions): Promise<HistoryList> => ask(LIST, options);

const RUN: Question<Settings> = { command: ["history", "run"], document: "history-run", options: SETTINGS };
/** One run whole, by its id or `latest`. */
export const historyRun = (run: string, options?: Settings): Promise<HistoryRun> => ask(RUN, options, [run]);

const DIFF: Question<Settings> = { command: ["history", "diff"], document: "history-diff", options: SETTINGS };
/** The change one run judged, with its text. */
export const historyDiff = (run: string, options?: Settings): Promise<HistoryDiff> => ask(DIFF, options, [run]);

const CONVERSATION: Question<Settings> = {
  command: ["history", "conversation"],
  document: "history-conversation",
  options: SETTINGS,
};
/** The whole transcript behind a verdict: conversation `index` of a run, as its oneharness records. */
export const historyConversation = (run: string, index: number, options?: Settings): Promise<HistoryConversation> =>
  ask(CONVERSATION, options, [run, index]);

const RULES: Question<HistoryRulesOptions> = {
  command: ["history", "rules"],
  document: "history-rules",
  options: { ...SETTINGS, ...RUNS, ...EVALUATIONS, ...PAGE, sort: true },
};
/** A page of rules, with how each has fared. */
export const historyRules = (options?: HistoryRulesOptions): Promise<HistoryRules> => ask(RULES, options);

const RULE: Question<HistoryRuleOptions> = {
  command: ["history", "rule"],
  document: "history-rule",
  options: { ...SETTINGS, ...RUNS, ...PAGE, outcome: true, sort: true },
};
/** One rule's history, by its id, or its name where only one rule has it. */
export const historyRule = (rule: string, options?: HistoryRuleOptions): Promise<HistoryRule> =>
  ask(RULE, options, [rule]);

const REFRESH: Question<HistoryRefreshOptions> = {
  command: ["history", "refresh"],
  document: "history-refresh",
  options: { ...SETTINGS, discovered_by: true },
};
/** Ask every discovery plugin, or one, for what is new, and say where each stands. */
export const historyRefresh = (options?: HistoryRefreshOptions): Promise<HistoryRefresh> => ask(REFRESH, options);

const USAGE: Question<Settings> = { command: ["history", "usage"], document: "history-usage", options: SETTINGS };
/** How much disk the history takes, and whose runs take it. */
export const historyUsage = (options?: Settings): Promise<HistoryUsage> => ask(USAGE, options);

const PRUNE: Question<HistoryPruneOptions> = {
  command: ["history", "prune"],
  document: "history-prune",
  options: { ...SETTINGS, before: true, keep: true, run: true, repository: true, yes: true },
};
/** Remove runs of this machine, or without `yes` count what that would remove. */
export const historyPrune = (options: HistoryPruneOptions): Promise<HistoryPrune> => ask(PRUNE, options);
