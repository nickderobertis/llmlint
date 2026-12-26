/* Generated from the tool's schema bundle. Do not edit. */

/**
 * What kind of file declares a rule.
 */
export type SourceKind = "plugin" | "file";
/**
 * A rule's id: the id of the source that declares it, `#`, and its name.
 * One definition is one rule in every repository that uses it. Nothing
 * stands before the `#` where the source was never recorded.
 */
export type RuleId = string;
/**
 * When a rule should be evaluated. Mirrors the `description`/verdict split: a
 * boolean is resolved deterministically by llmlint, a string is a
 * natural-language condition the judge decides about the change first.
 */
export type Relevance = boolean | string;
/**
 * The SHA-256, in lowercase hexadecimal, of what a judge is told of a rule:
 * two evaluations with one digest judged the same wording.
 */
export type Digest = string;
/**
 * Whether a discovery plugin answered.
 */
export type DiscoveryState = "ok" | "unavailable";
/**
 * Why a discovery plugin is unavailable.
 */
export type DiscoveryReason =
  | "not-yet-reached"
  | "not-started"
  | "crashed"
  | "timed-out"
  | "invalid-answer"
  | "unsupported-version"
  | "config"
  | "auth"
  | "rate-limited"
  | "unavailable";
/**
 * A moment, as RFC 3339 in UTC (`2026-07-04T15:30:00Z`).
 */
export type Timestamp = string;
/**
 * The llmlint command that ran, as typed (`lint`, `lint-config`). A later
 * llmlint may record others, which is no change to this document's shape.
 */
export type CommandName = string;
/**
 * A commit's full id, as git writes it: 40 (SHA-1) or 64 (SHA-256)
 * lowercase hexadecimal digits.
 */
export type CommitId = string;
/**
 * How much of a run was recorded.
 */
export type Recorded = "full" | "outcomes-only";
/**
 * How a rule came out of a run.
 */
export type Outcome = "pass" | "fail" | "not_relevant" | "skipped" | "ignored" | "errored";
/**
 * Whether the harness kept a conversation.
 */
export type ConversationState = "recorded" | "not-recorded";
/**
 * Why something a run points to cannot be given.
 */
export type Unavailable = "not-recorded" | "missing" | "unreadable" | "unreachable";
/**
 * What llmlint writes to a discovery plugin, as one JSON document on its
 * standard input.
 */
export type DiscoveryRequest =
  | {
      request: "discover";
      schema_version: 1;
      /**
       * The `cursor` the plugin last answered with; `null` the first time.
       */
      cursor: string | null;
    }
  | {
      request: "read";
      schema_version: 1;
      /**
       * The run's id.
       */
      run: string;
      what: ReadPart;
      /**
       * Which of the run's `conversations`, from 0; `null` for a `diff`.
       */
      index: number | null;
    };
/**
 * What part of a run to read.
 */
export type ReadPart = "diff" | "conversation";
/**
 * What a discovery plugin writes back, as one JSON document on its standard
 * output. Which answer it is shows in its members: `error` is read first, then
 * `diff`, then `conversation`.
 */
export type DiscoveryAnswer = DiscoveryRefusal | ReadDiff | ReadConversation | Discovered;
/**
 * What kept a discovery plugin from answering.
 */
export type DiscoveryErrorKind = "config" | "auth" | "rate-limited" | "unavailable";

/**
 * Every llmlint document, by name.
 */
export interface Documents {
  "rule-set": RuleSet;
  "history-overview": HistoryOverview;
  "history-list": HistoryList;
  "history-run": HistoryRun;
  "history-diff": HistoryDiff;
  "history-conversation": HistoryConversation;
  "history-rules": HistoryRules;
  "history-rule": HistoryRule;
  "history-usage": HistoryUsage;
  "history-prune": HistoryPrune;
  "history-refresh": HistoryRefresh;
  "discovery-request": DiscoveryRequest;
  "discovery-answer": DiscoveryAnswer;
}
/**
 * The rules one repository is judged by, complete on its own.
 */
export interface RuleSet {
  schema_version: 1;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: string | null;
  /**
   * Every file that declares or overrides one of the rules.
   */
  sources: Source[];
  agents: Agent[];
  /**
   * The rules, in config order.
   */
  rules: RuleDefinition[];
}
/**
 * The file that declares a rule.
 */
export interface Source {
  /**
   * `host/owner/name/path` where the file lives in a hosted repository,
   * whether it was read from a checkout or from a plugin address naming that
   * repository; else the plugin address without its pin; else `local:` and
   * the absolute path.
   */
  id: string;
  kind: SourceKind;
  /**
   * The hosted repository, as `host/owner/name`.
   */
  repository: string | null;
  /**
   * The file's path: in its repository, else on its machine.
   */
  path: string | null;
  /**
   * The commit, branch or tag the file was read at.
   */
  ref: string | null;
  /**
   * The version the file declares.
   */
  version: string | null;
  /**
   * The version the config asked for (the `1` of `…@1`).
   */
  pin: string | null;
  /**
   * Where a person can read the file.
   */
  url: string | null;
}
/**
 * An agent that judges rules.
 */
export interface Agent {
  /**
   * The agent's name, `default` for the one a rule naming none gets.
   */
  name: string;
  /**
   * The reviewer context its prompt gives it, empty when it sets none.
   */
  framing: string;
}
/**
 * One rule, as the judge is given it.
 */
export interface RuleDefinition {
  id: RuleId;
  /**
   * The rule's name.
   */
  name: string;
  /**
   * The invariant the judge evaluates.
   */
  description: string;
  /**
   * The name of the agent that judges it.
   */
  agent: string;
  /**
   * How many independent judges vote on it.
   */
  judges: number;
  /**
   * The files it covers.
   */
  files: RuleFiles;
  /**
   * `true` when it is always judged, `false` when never, else the condition
   * the judge decides first.
   */
  relevance: Relevance;
  /**
   * Whether the judge must give its reasoning.
   */
  rationale: boolean;
  /**
   * Whether every violation must name a file and a line.
   */
  require_line_attribution: boolean;
  /**
   * The file that declares it.
   */
  source: Source;
  /**
   * Where in that file, counted from 1.
   */
  line: number | null;
  /**
   * Where a person can read that line.
   */
  url: string | null;
  /**
   * The fields other configs changed, in the order they were applied.
   */
  overrides: RuleOverride[];
  digest: Digest;
}
/**
 * The globs that say which files a rule covers.
 */
export interface RuleFiles {
  include: string[];
  /**
   * Taken from what `include` selects.
   */
  exclude: string[];
}
/**
 * One field of a rule that a config changed from what the rule's source says.
 */
export interface RuleOverride {
  /**
   * The field's name, as a config spells it.
   */
  field: string;
  /**
   * The file that changed it.
   */
  source: Source;
  /**
   * Where in that file, counted from 1.
   */
  line: number | null;
  /**
   * Where a person can read that line.
   */
  url: string | null;
}
/**
 * Every repository llmlint has run in.
 */
export interface HistoryOverview {
  schema_version: 1;
  discovery: Discovery[];
  repositories: RepositoryOverview[];
  totals: Totals;
}
/**
 * One registered discovery plugin: a program supplying history from somewhere
 * other than this machine's files. It never holds the plugin's own error text
 * or a variable's value.
 */
export interface Discovery {
  /**
   * The name it is registered under.
   */
  name: string;
  state: DiscoveryState;
  /**
   * Why it is unavailable; `null` when `ok`.
   */
  reason: DiscoveryReason | null;
  /**
   * How long it asked to be left alone.
   */
  retry_after_seconds: number | null;
  /**
   * The names of the variables its entry asks for that are not set.
   */
  missing_env: string[];
  /**
   * When it last answered; `null` if never.
   */
  last_reached: Timestamp | null;
  /**
   * Whether the last refresh stopped with more to fetch.
   */
  more: boolean;
}
/**
 * One repository llmlint has run in.
 */
export interface RepositoryOverview {
  /**
   * The repository, as `host/owner/name`.
   */
  repository: string | null;
  /**
   * The directory of its latest run.
   */
  directory: string | null;
  runs: number;
  /**
   * Distinct rules evaluated.
   */
  rules: number;
  /**
   * Rules whose latest evaluation failed.
   */
  failing_rules: number;
  /**
   * When its latest run was.
   */
  last_run: Timestamp | null;
}
/**
 * What a set of repositories adds up to.
 */
export interface Totals {
  runs: number;
  /**
   * Distinct rules evaluated.
   */
  rules: number;
  /**
   * Rules whose latest evaluation failed.
   */
  failing_rules: number;
}
/**
 * A page of runs, newest first.
 */
export interface HistoryList {
  schema_version: 1;
  discovery: Discovery[];
  rows: RunRow[];
  /**
   * Asks for the next page; `null` on the last.
   */
  next_cursor: string | null;
  /**
   * How many rows every page holds together.
   */
  total: number;
}
/**
 * One run of llmlint.
 */
export interface RunRow {
  id: string;
  timestamp: Timestamp;
  command: CommandName;
  llmlint_version: string | null;
  exit_code: number | null;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: string | null;
  /**
   * The directory it ran in.
   */
  directory: string | null;
  counts: Counts;
  /**
   * The change it judged; `null` when it judged whole files, or when that was
   * never recorded (`recorded` tells the two apart).
   */
  diff: DiffFacts | null;
  /**
   * The labels the caller gave the run.
   */
  labels: {
    [k: string]: string;
  };
  /**
   * The labels the harness's own history holds for it.
   */
  harness_labels: {
    [k: string]: string;
  };
  recorded: Recorded;
  /**
   * The discovery plugin it came through, `local` being this machine's own
   * history. llmlint writes the registered name over whatever a
   * `discovery-answer` gives.
   */
  discovered_by: string;
}
/**
 * How many times each outcome occurred.
 */
export interface Counts {
  pass: number;
  fail: number;
  not_relevant: number;
  skipped: number;
  ignored: number;
  errored: number;
}
/**
 * The change a run judged.
 */
export interface DiffFacts {
  /**
   * The commit the change is taken from.
   */
  base: CommitId | null;
  /**
   * The commit judged; `null` when the working tree was.
   */
  head: CommitId | null;
  base_url: string | null;
  head_url: string | null;
  /**
   * Where a person can read the change.
   */
  compare_url: string | null;
  files: DiffFile[];
  /**
   * Whether the diff's text is kept (`history-diff` gives it).
   */
  patch: boolean;
}
/**
 * One file of a judged diff.
 */
export interface DiffFile {
  path: string;
  /**
   * Lines added; `null` where lines are not counted (a binary file).
   */
  added: number | null;
  /**
   * Lines removed; `null` where lines are not counted (a binary file).
   */
  removed: number | null;
}
/**
 * One run, with everything recorded about it.
 */
export interface HistoryRun {
  schema_version: 1;
  id: string;
  timestamp: Timestamp;
  command: CommandName;
  llmlint_version: string | null;
  exit_code: number | null;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: string | null;
  /**
   * The directory it ran in.
   */
  directory: string | null;
  counts: Counts;
  /**
   * The change it judged; `null` when it judged whole files, or when that was
   * never recorded (`recorded` tells the two apart).
   */
  diff: DiffFacts | null;
  /**
   * The labels the caller gave the run.
   */
  labels: {
    [k: string]: string;
  };
  /**
   * The labels the harness's own history holds for it.
   */
  harness_labels: {
    [k: string]: string;
  };
  recorded: Recorded;
  /**
   * The discovery plugin it came through, `local` being this machine's own
   * history. llmlint writes the registered name over whatever a
   * `discovery-answer` gives.
   */
  discovered_by: string;
  /**
   * The rules it ran with.
   */
  rule_set: RuleSet | null;
  outcomes: RuleOutcome[];
  /**
   * What kept judges from answering.
   */
  errors: string[];
  conversations: Conversation[];
}
/**
 * How one rule came out of one run.
 */
export interface RuleOutcome {
  rule_id: RuleId;
  outcome: Outcome;
  rationale: string | null;
  /**
   * `null` when no judge was asked.
   */
  votes: Votes | null;
  /**
   * Each judge's answer, empty where only the vote was kept.
   */
  judges: Judge[];
  violations: Violation[];
  /**
   * Why no judge was asked.
   */
  skip_reason: string | null;
  /**
   * Where it was judged: indexes, from 0, into the run's `conversations`.
   */
  conversations: number[];
}
/**
 * How the judges voted.
 */
export interface Votes {
  /**
   * How many voted.
   */
  total: number;
  /**
   * How many found that the rule held.
   */
  hold: number;
}
/**
 * One judge's answer.
 */
export interface Judge {
  /**
   * Whether it found the rule to apply; when not, `holds` means nothing.
   */
  relevant: boolean;
  holds: boolean;
  rationale: string | null;
  /**
   * What this judge reported, empty where only the rule's own were kept.
   */
  violations: Violation[];
}
/**
 * One place a rule was violated, as the judge reported it.
 */
export interface Violation {
  /**
   * The file, relative to the run's directory.
   */
  file: string | null;
  /**
   * The first line, counted from 1.
   */
  line: number | null;
  /**
   * The last line, where the violation spans several.
   */
  end_line: number | null;
  /**
   * What is wrong there.
   */
  message: string | null;
}
/**
 * One session a judge held with a model.
 */
export interface Conversation {
  /**
   * The rules judged in it.
   */
  rules: RuleId[];
  harness: string | null;
  model: string | null;
  /**
   * The harness's session id.
   */
  session: string | null;
  /**
   * The project the harness's history files it under.
   */
  project: string | null;
  /**
   * The directory of that history.
   */
  history_dir: string | null;
  /**
   * The records that history holds for it.
   */
  history_ids: string[];
  state: ConversationState;
}
/**
 * The change one run judged, with its text.
 */
export interface HistoryDiff {
  schema_version: 1;
  /**
   * The run's id.
   */
  run: string;
  /**
   * The change; `null` when the run judged no diff.
   */
  diff: DiffFacts | null;
  /**
   * The diff's text.
   */
  patch: string | null;
  /**
   * Why there is no `patch`: `not-recorded` when there was a diff and its text
   * was not kept. `null` when there is a `patch`, and when the run judged no
   * diff at all, since then nothing is missing.
   */
  unavailable: Unavailable | null;
}
/**
 * One conversation of one run, with its transcript.
 */
export interface HistoryConversation {
  schema_version: 1;
  /**
   * The run's id.
   */
  run: string;
  /**
   * Which of the run's `conversations`, from 0.
   */
  index: number;
  conversation: Conversation;
  /**
   * The session's records in file order, exactly as `oneharness history show
   * --format json` prints them.
   */
  records: unknown[] | null;
  /**
   * Why there are no `records`; `null` when there are.
   */
  unavailable: Unavailable | null;
}
/**
 * A page of rules, with how each has fared.
 */
export interface HistoryRules {
  schema_version: 1;
  discovery: Discovery[];
  sources: SourceCounts[];
  rows: RuleRow[];
  /**
   * Asks for the next page; `null` on the last.
   */
  next_cursor: string | null;
  /**
   * How many rows every page holds together.
   */
  total: number;
}
/**
 * A source and what its rules add up to.
 */
export interface SourceCounts {
  source: Source;
  /**
   * How many of its rules were evaluated.
   */
  rules: number;
  /**
   * Every evaluation of them.
   */
  counts: Counts;
}
/**
 * One rule and how it has fared.
 */
export interface RuleRow {
  definition: RuleDefinition;
  /**
   * The repositories it was evaluated in.
   */
  repositories: string[];
  counts: Counts;
  last_evaluated: Timestamp | null;
  last_failed: Timestamp | null;
  /**
   * Its newest 20 evaluations, oldest first.
   */
  recent: RecentEvaluation[];
}
/**
 * One evaluation of a rule, briefly.
 */
export interface RecentEvaluation {
  /**
   * The run's id.
   */
  run: string;
  timestamp: Timestamp;
  outcome: Outcome;
}
/**
 * One rule's history: a page of its evaluations, newest first.
 */
export interface HistoryRule {
  schema_version: 1;
  discovery: Discovery[];
  /**
   * The rule as last seen.
   */
  definition: RuleDefinition;
  /**
   * Its wordings, newest first.
   */
  versions: RuleVersion[];
  counts: Counts;
  evaluations: Evaluation[];
  /**
   * Asks for the next page of `evaluations`; `null` on the last.
   */
  next_cursor: string | null;
  /**
   * How many `evaluations` every page holds together.
   */
  total: number;
}
/**
 * One wording a rule has had.
 */
export interface RuleVersion {
  digest: Digest;
  description: string;
  first_seen: Timestamp;
  last_seen: Timestamp;
}
/**
 * One evaluation of a rule.
 */
export interface Evaluation {
  /**
   * The run's id.
   */
  run: string;
  timestamp: Timestamp;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: string | null;
  /**
   * The change judged.
   */
  diff: DiffFacts | null;
  outcome: Outcome;
  rationale: string | null;
  violations: Violation[];
  /**
   * Which wording was judged.
   */
  definition_digest: Digest | null;
}
/**
 * The disk history takes: this machine's own, and apart from it what is indexed
 * from each discovery plugin.
 */
export interface HistoryUsage {
  schema_version: 1;
  /**
   * The history directory.
   */
  directory: string;
  bytes: number;
  runs: number;
  /**
   * The part of `bytes` that kept diffs take.
   */
  diff_bytes: number;
  /**
   * When the oldest run was; `null` when there is none.
   */
  oldest: Timestamp | null;
  /**
   * When the newest run was; `null` when there is none.
   */
  newest: Timestamp | null;
  repositories: RepositoryUsage[];
  discovered: DiscoveredUsage[];
}
/**
 * The disk one repository's history takes.
 */
export interface RepositoryUsage {
  /**
   * The repository, as `host/owner/name`.
   */
  repository: string | null;
  runs: number;
  bytes: number;
}
/**
 * The disk what is indexed from one discovery plugin takes.
 */
export interface DiscoveredUsage {
  /**
   * The discovery plugin's name.
   */
  name: string;
  bytes: number;
}
/**
 * What a prune removes.
 */
export interface HistoryPrune {
  schema_version: 1;
  runs: number;
  bytes: number;
  /**
   * Whether it was removed, rather than only counted.
   */
  applied: boolean;
}
/**
 * Where each discovery plugin stands after being asked for what is new.
 */
export interface HistoryRefresh {
  schema_version: 1;
  discovery: Discovery[];
}
/**
 * The answer to any request a discovery plugin cannot serve.
 */
export interface DiscoveryRefusal {
  schema_version: 1;
  error: DiscoveryError;
}
/**
 * A discovery plugin's failure to answer.
 */
export interface DiscoveryError {
  kind: DiscoveryErrorKind;
  /**
   * How long to leave it alone.
   */
  retry_after_seconds: number | null;
}
/**
 * The answer to a `read` of a `diff`.
 */
export interface ReadDiff {
  schema_version: 1;
  diff: HistoryDiff;
}
/**
 * The answer to a `read` of a `conversation`.
 */
export interface ReadConversation {
  schema_version: 1;
  conversation: HistoryConversation;
}
/**
 * What a discovery plugin found: its answer to `discover`.
 */
export interface Discovered {
  schema_version: 1;
  /**
   * Runs recorded since the request's `cursor`.
   */
  runs: HistoryRun[];
  /**
   * The rules repositories are judged by, runs or none.
   */
  rule_sets: RuleSet[];
  /**
   * What the next `discover` should carry to get only what is newer.
   */
  cursor: string | null;
  /**
   * Whether there is already more to ask for.
   */
  more: boolean;
}
