import type {
  DiscoveredUsage,
  Judge,
  RepositoryUsage,
  RuleFiles,
  RuleOverride,
  SourceCounts,
  Totals,
  Votes,
} from "@llmlint/sdk";
import { anything, type Check, flag, list, maybe, named, number, object, oneOf, text } from "../shared/check.ts";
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
  Links,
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
} from "./types.ts";

const version = oneOf(1);
const unavailable = maybe(oneOf("not-recorded", "missing", "unreadable", "unreachable"));

export const outcome: Check<Outcome> = oneOf("pass", "fail", "not_relevant", "skipped", "ignored", "errored");

export const counts: Check<Counts> = object<Counts>({
  pass: number,
  fail: number,
  not_relevant: number,
  skipped: number,
  ignored: number,
  errored: number,
});

export const discovery: Check<Discovery[]> = list(
  object<Discovery>({
    name: text,
    state: oneOf("ok", "unavailable"),
    reason: maybe(
      oneOf(
        "not-yet-reached",
        "not-started",
        "crashed",
        "timed-out",
        "invalid-answer",
        "unsupported-version",
        "config",
        "auth",
        "rate-limited",
        "unavailable",
      ),
    ),
    retry_after_seconds: maybe(number),
    missing_env: list(text),
    last_reached: maybe(text),
    more: flag,
  }),
);

export const source: Check<Source> = object<Source>({
  id: text,
  kind: oneOf("plugin", "file"),
  repository: maybe(text),
  path: maybe(text),
  ref: maybe(text),
  version: maybe(text),
  pin: maybe(text),
  url: maybe(text),
});

const relevance: Check<boolean | string> = (value, at) =>
  typeof value === "boolean" || typeof value === "string" ? undefined : at;

const definition: Check<RuleDefinition> = object<RuleDefinition>({
  id: text,
  name: text,
  description: text,
  agent: text,
  judges: number,
  files: object<RuleFiles>({ include: list(text), exclude: list(text) }),
  relevance,
  rationale: flag,
  require_line_attribution: flag,
  source,
  line: maybe(number),
  url: maybe(text),
  overrides: list(object<RuleOverride>({ field: text, source, line: maybe(number), url: maybe(text) })),
  digest: text,
});

const ruleSet: Check<RuleSet> = object<RuleSet>({
  schema_version: version,
  repository: maybe(text),
  sources: list(source),
  agents: list(object<Agent>({ name: text, framing: text })),
  rules: list(definition),
});

const diff: Check<DiffFacts> = object<DiffFacts>({
  base: maybe(text),
  head: maybe(text),
  base_url: maybe(text),
  head_url: maybe(text),
  compare_url: maybe(text),
  files: list(object<DiffFile>({ path: text, added: maybe(number), removed: maybe(number) })),
  patch: flag,
});

const runMembers = {
  id: text,
  timestamp: text,
  command: text,
  llmlint_version: maybe(text),
  exit_code: maybe(number),
  repository: maybe(text),
  directory: maybe(text),
  counts,
  diff: maybe(diff),
  labels: named(text),
  harness_labels: named(text),
  recorded: oneOf("full", "outcomes-only"),
  discovered_by: text,
};

export const violations: Check<Violation[]> = list(
  object<Violation>({ file: maybe(text), line: maybe(number), end_line: maybe(number), message: maybe(text) }),
);

const conversation: Check<Conversation> = object<Conversation>({
  rules: list(text),
  harness: maybe(text),
  model: maybe(text),
  session: maybe(text),
  project: maybe(text),
  history_dir: maybe(text),
  history_ids: list(text),
  state: oneOf("recorded", "not-recorded"),
});

const page = { schema_version: version, discovery, next_cursor: maybe(text), total: number };

export const versions: Check<RuleVersion[]> = list(
  object<RuleVersion>({ digest: text, description: text, first_seen: text, last_seen: text }),
);

export const discovered: Check<DiscoveredUsage[]> = list(object<DiscoveredUsage>({ name: text, bytes: number }));

export const overviewCheck: Check<HistoryOverview> = object<HistoryOverview>({
  schema_version: version,
  discovery,
  repositories: list(
    object<RepositoryOverview>({
      repository: maybe(text),
      directory: maybe(text),
      runs: number,
      rules: number,
      failing_rules: number,
      last_run: maybe(text),
    }),
  ),
  totals: object<Totals>({ runs: number, rules: number, failing_rules: number }),
});

export const runsCheck: Check<HistoryList> = object<HistoryList>({ ...page, rows: list(object<RunRow>(runMembers)) });

export const runCheck: Check<HistoryRun> = object<HistoryRun>({
  schema_version: version,
  ...runMembers,
  rule_set: maybe(ruleSet),
  outcomes: list(
    object<RuleOutcome>({
      rule_id: text,
      outcome,
      rationale: maybe(text),
      votes: maybe(object<Votes>({ total: number, hold: number })),
      judges: list(
        object<Judge>({ outcome: oneOf("pass", "fail", "not_relevant"), rationale: maybe(text), violations }),
      ),
      violations,
      skip_reason: maybe(oneOf("no-files", "all-files-ignored", "never-relevant")),
      conversations: list(number),
    }),
  ),
  errors: list(text),
  conversations: list(conversation),
});

export const diffCheck: Check<HistoryDiff> = object<HistoryDiff>({
  schema_version: version,
  run: text,
  diff: maybe(diff),
  patch: maybe(text),
  unavailable,
});

export const conversationCheck: Check<HistoryConversation> = object<HistoryConversation>({
  schema_version: version,
  run: text,
  index: number,
  conversation,
  records: maybe(list(anything)),
  unavailable,
});

export const rulesCheck: Check<HistoryRules> = object<HistoryRules>({
  ...page,
  sources: list(object<SourceCounts>({ source, rules: number, counts })),
  rows: list(
    object<RuleRow>({
      definition,
      repositories: list(text),
      counts,
      last_evaluated: maybe(text),
      last_failed: maybe(text),
      recent: list(object<RecentEvaluation>({ run: text, timestamp: text, outcome })),
    }),
  ),
});

export const ruleCheck: Check<HistoryRule> = object<HistoryRule>({
  ...page,
  definition,
  versions,
  counts,
  evaluations: list(
    object<Evaluation>({
      run: text,
      timestamp: text,
      repository: maybe(text),
      diff: maybe(diff),
      outcome,
      rationale: maybe(text),
      violations,
      definition_digest: maybe(text),
    }),
  ),
});

export const usageCheck: Check<HistoryUsage> = object<HistoryUsage>({
  schema_version: version,
  directory: text,
  bytes: number,
  runs: number,
  diff_bytes: number,
  oldest: maybe(text),
  newest: maybe(text),
  repositories: list(object<RepositoryUsage>({ repository: maybe(text), runs: number, bytes: number })),
  discovered,
});

export const pruneCheck: Check<HistoryPrune> = object<HistoryPrune>({
  schema_version: version,
  runs: number,
  bytes: number,
  applied: flag,
});

export const linksCheck: Check<Links> = object<Links>({
  state: oneOf("ready", "pending", "unavailable"),
  reason: maybe(text),
  found: maybe(text),
  needs: maybe(text),
});
