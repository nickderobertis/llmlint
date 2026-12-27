/* Generated from the tool's schema bundle. Do not edit. */

/**
 * A rule's id: the id of the source that declares it, `#`, and its name.
 * One definition is one rule in every repository that uses it. Nothing
 * stands before the `#` where the source was never recorded.
 */
export type RuleId = string;
/**
 * A rule's verdict.
 */
export type Verdict = "pass" | "fail";
/**
 * A hosted repository, as `host/owner/name`. An owner may itself be nested
 * (`host/group/team/name`).
 */
export type RepositoryId = string;
/**
 * A web address a person can open.
 */
export type Url = string;
/**
 * A file's path as it was recorded: never blank, and otherwise unchecked,
 * since a file may have any name and a judge may misname one.
 */
export type FilePath = string;
/**
 * Which side of a change a place is on.
 */
export type Side = "after" | "before";
/**
 * The name a discovery plugin is registered under.
 */
export type DiscoveryName = string;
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
 * An environment variable's name.
 */
export type VariableName = string;
/**
 * A moment, as RFC 3339 in UTC (`2026-07-04T15:30:00Z`).
 */
export type Timestamp = string;
/**
 * The id of one suite run.
 */
export type SuiteId = string;
/**
 * A directory's absolute path, on whichever platform recorded it.
 */
export type Directory = string;
/**
 * A released tool's version (`0.5.0`).
 */
export type ToolVersion = string;
/**
 * A label's value: 1 to 256 characters, none of them a control character.
 */
export type LabelValue = string;
/**
 * Where a row came from: `local`, this machine's own history, or the name of the discovery plugin it came through.
 */
export type DiscoveredBy = "local" | DiscoveryName;
/**
 * Where a page starts: given back as it came, and read by nothing else.
 */
export type PageCursor = string;
/**
 * llmlint-test's own word for how a case ended (`passed`, `errored`): shown,
 * never interpreted. A later llmlint-test may use others, which is no change
 * to this document's shape.
 */
export type CaseStatus = string;
/**
 * The id of one llmlint run.
 */
export type RunId = string;
/**
 * Whether the harness kept a conversation.
 */
export type ConversationState = "recorded" | "not-recorded";
/**
 * One expectation of a case, and what llmlint said.
 */
export type Expectation =
  | {
      rule: RuleRef;
      /**
       * Whether it held; `null` when the case ended before it was decided.
       */
      met: boolean | null;
      /**
       * The outcome llmlint gave the rule.
       */
      actual: Outcome | null;
      /**
       * The rationale llmlint gave.
       */
      rationale: string | null;
      /**
       * The violations llmlint gave.
       */
      violations: Violation[];
      /**
       * Why it did or did not hold.
       */
      reason: string | null;
      /**
       * Every place llmlint named, for `at` alone.
       */
      cited: Place[];
      kind: "result";
      expected: Verdict;
    }
  | {
      rule: RuleRef;
      /**
       * Whether it held; `null` when the case ended before it was decided.
       */
      met: boolean | null;
      /**
       * The outcome llmlint gave the rule.
       */
      actual: Outcome | null;
      /**
       * The rationale llmlint gave.
       */
      rationale: string | null;
      /**
       * The violations llmlint gave.
       */
      violations: Violation[];
      /**
       * Why it did or did not hold.
       */
      reason: string | null;
      /**
       * Every place llmlint named, for `at` alone.
       */
      cited: Place[];
      kind: "relevant";
      expected: boolean;
    }
  | {
      rule: RuleRef;
      /**
       * Whether it held; `null` when the case ended before it was decided.
       */
      met: boolean | null;
      /**
       * The outcome llmlint gave the rule.
       */
      actual: Outcome | null;
      /**
       * The rationale llmlint gave.
       */
      rationale: string | null;
      /**
       * The violations llmlint gave.
       */
      violations: Violation[];
      /**
       * Why it did or did not hold.
       */
      reason: string | null;
      /**
       * Every place llmlint named, for `at` alone.
       */
      cited: Place[];
      kind: "rationale";
      expected: string;
    }
  | {
      rule: RuleRef;
      /**
       * Whether it held; `null` when the case ended before it was decided.
       */
      met: boolean | null;
      /**
       * The outcome llmlint gave the rule.
       */
      actual: Outcome | null;
      /**
       * The rationale llmlint gave.
       */
      rationale: string | null;
      /**
       * The violations llmlint gave.
       */
      violations: Violation[];
      /**
       * Why it did or did not hold.
       */
      reason: string | null;
      /**
       * Every place llmlint named, for `at` alone.
       */
      cited: Place[];
      kind: "at";
      expected: Place;
    };
/**
 * The id of a file that declares rules: `host/owner/name/path` where the file
 * lives in a hosted repository, whether it was read from a checkout or from a
 * plugin address naming that repository; else the plugin address without its
 * pin; else `local:` and the absolute path. A file on the machine a discovery
 * plugin reads has the name that plugin is registered under in place of `local`.
 */
export type SourceId = string;
/**
 * What kind of file declares a rule.
 */
export type SourceKind = "plugin" | "file";
/**
 * What a file was read at: a commit, a branch or a tag.
 */
export type Revision = string;
/**
 * The version a rule set declares: 1 to 3 numbers (`2`, `2.1`, `2.1.0`).
 */
export type DeclaredVersion = string;
/**
 * The version of a rule set a config asks for: the leading numbers of the ones
 * it takes (the `1` of `…@1`).
 */
export type VersionPin = string;
/**
 * How a rule came out of a run.
 */
export type Outcome = "pass" | "fail" | "not_relevant" | "skipped" | "ignored" | "errored";
/**
 * The SHA-256, in lowercase hexadecimal, of what a judge is told of a rule:
 * two evaluations with one digest judged the same wording.
 */
export type Digest = string;
/**
 * What part of a case's lint run to read.
 */
export type LintPart = "run" | "diff" | "conversation";
/**
 * llmlint's own `history-run` document, as llmlint wrote it; `llmlint schema history-run` describes it.
 */
export type LlmlintRun = HistoryRun;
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
 * A pattern that selects files by path.
 */
export type Glob = string;
/**
 * When a rule should be evaluated. Mirrors the `description`/verdict split: a
 * boolean is resolved deterministically by llmlint, a string is a
 * natural-language condition the judge decides about the change first.
 */
export type Relevance = boolean | string;
/**
 * The name of a rule's field, as a config spells it (`judges`). A later
 * llmlint may give a rule others, which is no change to this document's
 * shape.
 */
export type FieldName = string;
/**
 * What one judge found, in the words `Outcome` has for it.
 */
export type JudgeOutcome = "pass" | "fail" | "not_relevant";
/**
 * Why no judge was asked about a rule.
 */
export type SkipReason = "no-files" | "all-files-ignored" | "never-relevant";
/**
 * A harness's name, as oneharness spells it (`claude-code`).
 */
export type HarnessName = string;
/**
 * A model's name, as its harness spells it.
 */
export type ModelName = string;
/**
 * The harness's own id of a session.
 */
export type SessionId = string;
/**
 * The project the harness's history files a session under.
 */
export type ProjectId = string;
/**
 * The id of one record in the harness's history.
 */
export type HistoryRecordId = string;
/**
 * llmlint's own `history-diff` document, as llmlint wrote it; `llmlint schema history-diff` describes it.
 */
export type LlmlintDiff = HistoryDiff;
/**
 * Why something a run points to cannot be given.
 */
export type Unavailable = "not-recorded" | "missing" | "unreadable" | "unreachable";
/**
 * llmlint's own `history-conversation` document, as llmlint wrote it; `llmlint schema history-conversation` describes it.
 */
export type LlmlintConversation = HistoryConversation;
/**
 * Why llmlint could not be asked about a case's lint run.
 */
export type LintUnavailable = "no-lint-run" | "missing" | "older-llmlint" | "unreachable";
/**
 * What llmlint-test writes to a discovery plugin, as one JSON document on its
 * standard input.
 */
export type TestDiscoveryRequest =
  | {
      request: "discover";
      schema_version: 1;
      /**
       * The `cursor` the plugin last answered with; `null` the first time.
       */
      cursor: DiscoveryCursor | null;
    }
  | {
      request: "read";
      schema_version: 1;
      /**
       * The suite run's id.
       */
      suite: SuiteId;
      /**
       * The case's name.
       */
      case: string;
      what: LintPart;
      /**
       * Which of the lint run's `conversations`, from 0; `null` for a `run` or
       * a `diff`.
       */
      index: number | null;
    };
/**
 * How far a discovery plugin has been read: its own word, given back as it
 * came.
 */
export type DiscoveryCursor = string;
/**
 * What a discovery plugin writes back, as one JSON document on its standard
 * output. Which answer it is shows in its members: `error` is read first, then
 * `lint`.
 */
export type TestDiscoveryAnswer = TestDiscoveryRefusal | TestRead | TestDiscovered;
/**
 * What kept a discovery plugin from answering.
 */
export type DiscoveryErrorKind = "config" | "auth" | "rate-limited" | "unavailable";

/**
 * Every llmlint-test document, by name.
 */
export interface Documents {
  "rule-examples": RuleExamples;
  "test-suites": TestSuites;
  "test-suite": TestSuite;
  "test-cases": TestCases;
  "test-case": TestCase;
  "test-evaluations": TestEvaluations;
  "test-lint": TestLint;
  "test-usage": TestUsage;
  "test-prune": TestPrune;
  "test-refresh": TestRefresh;
  "test-discovery-request": TestDiscoveryRequest;
  "test-discovery-answer": TestDiscoveryAnswer;
}
/**
 * Passing and failing examples of rules, complete on its own.
 */
export interface RuleExamples {
  schema_version: 1;
  examples: Example[];
}
/**
 * One case and what its expectations say of one rule, for showing the rule by.
 */
export interface Example {
  /**
   * The rule's id; `null` for a rule no config declares.
   */
  rule_id: RuleId | null;
  /**
   * The rule's name.
   */
  rule: string;
  /**
   * What the rule should say of the change.
   */
  verdict: Verdict;
  /**
   * The case's name.
   */
  case: string;
  /**
   * The commit's subject line.
   */
  subject: string | null;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  commit: string;
  /**
   * The commit's parent; `null` for a root commit.
   */
  base: string | null;
  /**
   * The pull request whose history holds the commit, where the case names one.
   */
  pull_request: number | null;
  /**
   * Where a person can read the commit.
   */
  url: Url | null;
  /**
   * The paths the commit changed.
   */
  files: FilePath[];
  /**
   * The commit's own change, as a diff.
   */
  patch: string;
  /**
   * Where the case expects the rule to be violated, empty when it says
   * nothing.
   */
  at: Place[];
  /**
   * What the case expects the rule's rationale to say, empty when it says
   * nothing.
   */
  rationales: string[];
}
/**
 * A place in a commit's change.
 */
export interface Place {
  path: string;
  start: Position;
  end: Position;
  side: Side;
  /**
   * What stands there, read from the commit and never written by a person.
   */
  text: string;
}
/**
 * One end of a place.
 */
export interface Position {
  /**
   * Counted from 1.
   */
  line: number;
  /**
   * Counted from 1; `null` when the place is whole lines.
   */
  column: number | null;
}
/**
 * A page of suite runs, newest first.
 */
export interface TestSuites {
  schema_version: 1;
  discovery: Discovery[];
  rows: SuiteRow[];
  /**
   * Asks for the next page; `null` on the last.
   */
  next_cursor: PageCursor | null;
  /**
   * How many rows every page holds together.
   */
  total: number;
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
  name: DiscoveryName;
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
  missing_env: VariableName[];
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
 * One execution of llmlint-test.
 */
export interface SuiteRow {
  id: SuiteId;
  started: Timestamp;
  finished: Timestamp | null;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  /**
   * The directory it ran in.
   */
  directory: Directory | null;
  /**
   * llmlint-test's version.
   */
  tool_version: ToolVersion;
  llmlint_version: ToolVersion | null;
  /**
   * The labels the harness's own history holds for it.
   */
  harness_labels: {
    [k: string]: LabelValue;
  };
  /**
   * How many cases it ran. A `test-suite` holds the cases themselves too, as
   * `cases`.
   */
  case_count: number;
  /**
   * How many of them answered as expected.
   */
  passed_count: number;
  /**
   * The discovery plugin it came through, `local` being this machine's own
   * history. llmlint-test writes the registered name over whatever a
   * `test-discovery-answer` gives.
   */
  discovered_by: DiscoveredBy;
}
/**
 * One suite run, with every case it ran.
 */
export interface TestSuite {
  schema_version: 1;
  id: SuiteId;
  started: Timestamp;
  finished: Timestamp | null;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  /**
   * The directory it ran in.
   */
  directory: Directory | null;
  /**
   * llmlint-test's version.
   */
  tool_version: ToolVersion;
  llmlint_version: ToolVersion | null;
  /**
   * The labels the harness's own history holds for it.
   */
  harness_labels: {
    [k: string]: LabelValue;
  };
  /**
   * How many cases it ran. A `test-suite` holds the cases themselves too, as
   * `cases`.
   */
  case_count: number;
  /**
   * How many of them answered as expected.
   */
  passed_count: number;
  /**
   * The discovery plugin it came through, `local` being this machine's own
   * history. llmlint-test writes the registered name over whatever a
   * `test-discovery-answer` gives.
   */
  discovered_by: DiscoveredBy;
  /**
   * Every case it ran, in the order it ran them; `case_count` is how many.
   */
  cases: CaseRun[];
}
/**
 * One case, as one suite run ran it.
 */
export interface CaseRun {
  name: string;
  /**
   * The commit's subject line.
   */
  subject: string | null;
  commit: string;
  /**
   * The commit's parent; `null` for a root commit.
   */
  base: string | null;
  /**
   * The pull request whose history holds the commit, where the case names one.
   */
  pull_request: number | null;
  /**
   * Where a person can read the commit.
   */
  url: Url | null;
  /**
   * llmlint-test's own word for how it ended: shown, never interpreted.
   */
  status: CaseStatus;
  /**
   * Why it ended without the result its status implies, as the report says
   * it; `null` when there is nothing to say.
   */
  reason: string | null;
  /**
   * Whether it answered as expected.
   */
  passed: boolean;
  seconds: number;
  /**
   * The id of its llmlint run; `null` where llmlint never ran.
   */
  lint_run: RunId | null;
  conversations: CaseConversation[];
  expectations: Expectation[];
}
/**
 * One conversation of a case's lint run, briefly.
 */
export interface CaseConversation {
  /**
   * Which of the lint run's `conversations`, from 0.
   */
  index: number;
  /**
   * The rules judged in it.
   */
  rules: RuleId[];
  state: ConversationState;
}
/**
 * A rule, as a test names it.
 */
export interface RuleRef {
  /**
   * The rule's id, which joins its tests to its history; `null` for a rule no
   * config declares.
   */
  id: RuleId | null;
  name: string;
  /**
   * The file that declares it.
   */
  source: Source | null;
  /**
   * Where a person can read it.
   */
  url: Url | null;
}
/**
 * The file that declares a rule.
 */
export interface Source {
  id: SourceId;
  kind: SourceKind;
  /**
   * The hosted repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  /**
   * The file's path: in its repository, else on its machine.
   */
  path: FilePath | null;
  /**
   * The commit, branch or tag the file was read at.
   */
  ref: Revision | null;
  /**
   * The version the file declares.
   */
  version: DeclaredVersion | null;
  /**
   * The version the config asked for (the `1` of `…@1`).
   */
  pin: VersionPin | null;
  /**
   * Where a person can read the file.
   */
  url: Url | null;
}
/**
 * One place a rule was violated, as the judge reported it.
 */
export interface Violation {
  /**
   * The file, relative to the run's directory.
   */
  file: FilePath | null;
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
 * A page of cases, with how each has fared.
 */
export interface TestCases {
  schema_version: 1;
  discovery: Discovery[];
  rows: CaseRow[];
  /**
   * Asks for the next page; `null` on the last.
   */
  next_cursor: PageCursor | null;
  /**
   * How many rows every page holds together.
   */
  total: number;
}
/**
 * One case and how it has fared.
 */
export interface CaseRow {
  name: string;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  /**
   * The commit's subject line.
   */
  subject: string | null;
  commit: string;
  /**
   * The commit's parent; `null` for a root commit.
   */
  base: string | null;
  /**
   * The pull request whose history holds the commit, where the case names one.
   */
  pull_request: number | null;
  /**
   * Where a person can read the commit.
   */
  url: Url | null;
  /**
   * The rules it expects something of.
   */
  rules: RuleRef[];
  /**
   * How its latest run ended, in llmlint-test's own word: shown, never
   * interpreted.
   */
  status: CaseStatus;
  /**
   * Whether its latest run answered as expected.
   */
  passed: boolean;
  /**
   * When its latest run was.
   */
  last_run: Timestamp;
  /**
   * Its newest 20 runs, oldest first.
   */
  recent: RecentCase[];
}
/**
 * One run of a case, briefly.
 */
export interface RecentCase {
  /**
   * The suite run's id.
   */
  suite: SuiteId;
  timestamp: Timestamp;
  /**
   * llmlint-test's own word for how it ended: shown, never interpreted.
   */
  status: CaseStatus;
  passed: boolean;
}
/**
 * One case and a page of its runs, newest first.
 */
export interface TestCase {
  schema_version: 1;
  discovery: Discovery[];
  name: string;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  /**
   * The commit's subject line.
   */
  subject: string | null;
  commit: string;
  /**
   * The commit's parent; `null` for a root commit.
   */
  base: string | null;
  /**
   * The pull request whose history holds the commit, where the case names one.
   */
  pull_request: number | null;
  /**
   * Where a person can read the commit.
   */
  url: Url | null;
  /**
   * The rules it expects something of.
   */
  rules: RuleRef[];
  /**
   * How its latest run ended, in llmlint-test's own word: shown, never
   * interpreted.
   */
  status: CaseStatus;
  /**
   * Whether its latest run answered as expected.
   */
  passed: boolean;
  /**
   * When its latest run was.
   */
  last_run: Timestamp;
  /**
   * Its newest 20 runs, oldest first.
   */
  recent: RecentCase[];
  runs: CaseRunInSuite[];
  /**
   * Asks for the next page of `runs`; `null` on the last.
   */
  next_cursor: PageCursor | null;
  /**
   * How many `runs` every page holds together.
   */
  total: number;
}
/**
 * One run of one case, with the suite run it was part of.
 */
export interface CaseRunInSuite {
  /**
   * The suite run's id.
   */
  suite: SuiteId;
  timestamp: Timestamp;
  name: string;
  /**
   * The commit's subject line.
   */
  subject: string | null;
  commit: string;
  /**
   * The commit's parent; `null` for a root commit.
   */
  base: string | null;
  /**
   * The pull request whose history holds the commit, where the case names one.
   */
  pull_request: number | null;
  /**
   * Where a person can read the commit.
   */
  url: Url | null;
  /**
   * llmlint-test's own word for how it ended: shown, never interpreted.
   */
  status: CaseStatus;
  /**
   * Why it ended without the result its status implies, as the report says
   * it; `null` when there is nothing to say.
   */
  reason: string | null;
  /**
   * Whether it answered as expected.
   */
  passed: boolean;
  seconds: number;
  /**
   * The id of its llmlint run; `null` where llmlint never ran.
   */
  lint_run: RunId | null;
  conversations: CaseConversation[];
  expectations: Expectation[];
}
/**
 * Every time a test judged one rule: a page of them, newest first.
 */
export interface TestEvaluations {
  schema_version: 1;
  discovery: Discovery[];
  rule: RuleRef;
  /**
   * Its wordings, newest first.
   */
  versions: RuleVersion[];
  counts: Counts;
  evaluations: TestEvaluation[];
  /**
   * Asks for the next page of `evaluations`; `null` on the last.
   */
  next_cursor: PageCursor | null;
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
 * One time a test judged a rule.
 */
export interface TestEvaluation {
  /**
   * The suite run's id.
   */
  suite: SuiteId;
  /**
   * The case's name.
   */
  case: string;
  timestamp: Timestamp;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  commit: string;
  /**
   * Where a person can read the commit.
   */
  url: Url | null;
  /**
   * The paths the commit changed.
   */
  files: FilePath[];
  outcome: Outcome;
  rationale: string | null;
  violations: Violation[];
  /**
   * Which wording was judged.
   */
  definition_digest: Digest | null;
}
/**
 * The lint run behind one case of one suite run, or a part of it.
 */
export interface TestLint {
  schema_version: 1;
  /**
   * The suite run's id.
   */
  suite: SuiteId;
  /**
   * The case's name.
   */
  case: string;
  /**
   * Which of `run`, `diff` and `conversation` is given.
   */
  what: LintPart;
  run: LlmlintRun | null;
  diff: LlmlintDiff | null;
  conversation: LlmlintConversation | null;
  /**
   * Why none is given; `null` when one is.
   */
  unavailable: LintUnavailable | null;
  /**
   * The llmlint version `older-llmlint` asks for.
   */
  needs: ToolVersion | null;
}
/**
 * One run, with everything recorded about it.
 */
export interface HistoryRun {
  schema_version: 1;
  id: RunId;
  timestamp: Timestamp;
  command: CommandName;
  llmlint_version: ToolVersion | null;
  exit_code: number | null;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  /**
   * The directory it ran in.
   */
  directory: Directory | null;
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
    [k: string]: LabelValue;
  };
  /**
   * The labels the harness's own history holds for it.
   */
  harness_labels: {
    [k: string]: LabelValue;
  };
  recorded: Recorded;
  /**
   * The discovery plugin it came through, `local` being this machine's own
   * history. llmlint writes the registered name over whatever a
   * `discovery-answer` gives.
   */
  discovered_by: DiscoveredBy;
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
  base_url: Url | null;
  head_url: Url | null;
  /**
   * Where a person can read the change.
   */
  compare_url: Url | null;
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
  path: FilePath;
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
 * The rules one repository is judged by, complete on its own.
 */
export interface RuleSet {
  schema_version: 1;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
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
  url: Url | null;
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
  include: Glob[];
  /**
   * Taken from what `include` selects.
   */
  exclude: Glob[];
}
/**
 * One field of a rule that a config changed from what the rule's source says.
 */
export interface RuleOverride {
  /**
   * The field's name, as a config spells it.
   */
  field: FieldName;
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
  url: Url | null;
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
  skip_reason: SkipReason | null;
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
  outcome: JudgeOutcome;
  rationale: string | null;
  /**
   * What this judge reported, empty where only the rule's own were kept.
   */
  violations: Violation[];
}
/**
 * One session a judge held with a model.
 */
export interface Conversation {
  /**
   * The rules judged in it.
   */
  rules: RuleId[];
  harness: HarnessName | null;
  model: ModelName | null;
  /**
   * The harness's session id.
   */
  session: SessionId | null;
  /**
   * The project the harness's history files it under.
   */
  project: ProjectId | null;
  /**
   * The directory of that history.
   */
  history_dir: Directory | null;
  /**
   * The records that history holds for it.
   */
  history_ids: HistoryRecordId[];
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
  run: RunId;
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
  run: RunId;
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
 * The disk suite runs take: this machine's own, and apart from it what is
 * indexed from each discovery plugin.
 */
export interface TestUsage {
  schema_version: 1;
  /**
   * The history directory.
   */
  directory: Directory;
  bytes: number;
  suites: number;
  /**
   * The part of `bytes` that the suites' lint runs take.
   */
  lint_bytes: number;
  /**
   * When the oldest suite run was; `null` when there is none.
   */
  oldest: Timestamp | null;
  /**
   * When the newest suite run was; `null` when there is none.
   */
  newest: Timestamp | null;
  repositories: RepositoryTestUsage[];
  discovered: DiscoveredUsage[];
}
/**
 * The disk one repository's suite runs take.
 */
export interface RepositoryTestUsage {
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  suites: number;
  bytes: number;
}
/**
 * The disk what is indexed from one discovery plugin takes.
 */
export interface DiscoveredUsage {
  /**
   * The discovery plugin's name.
   */
  name: DiscoveryName;
  bytes: number;
}
/**
 * What a prune removes.
 */
export interface TestPrune {
  schema_version: 1;
  suites: number;
  /**
   * The suites' lint runs.
   */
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
export interface TestRefresh {
  schema_version: 1;
  discovery: Discovery[];
}
/**
 * The answer to any request a discovery plugin cannot serve.
 */
export interface TestDiscoveryRefusal {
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
 * The answer to a `read`.
 */
export interface TestRead {
  schema_version: 1;
  lint: TestLint;
}
/**
 * What a discovery plugin found: its answer to `discover`.
 */
export interface TestDiscovered {
  schema_version: 1;
  /**
   * Suite runs recorded since the request's `cursor`.
   */
  suites: TestSuite[];
  /**
   * Every rule judged in those suite runs, one no case expects anything of
   * included.
   */
  evaluations: RuleEvaluation[];
  /**
   * The wording behind every `definition_digest` in `evaluations`: an answer
   * naming one it does not carry here, for that rule, is refused.
   */
  wordings: Wording[];
  /**
   * What the next `discover` should carry to get only what is newer.
   */
  cursor: DiscoveryCursor | null;
  /**
   * Whether there is already more to ask for.
   */
  more: boolean;
}
/**
 * One time a test judged a rule, with the rule.
 */
export interface RuleEvaluation {
  rule: RuleRef;
  /**
   * The suite run's id.
   */
  suite: SuiteId;
  /**
   * The case's name.
   */
  case: string;
  timestamp: Timestamp;
  /**
   * The repository, as `host/owner/name`.
   */
  repository: RepositoryId | null;
  commit: string;
  /**
   * Where a person can read the commit.
   */
  url: Url | null;
  /**
   * The paths the commit changed.
   */
  files: FilePath[];
  outcome: Outcome;
  rationale: string | null;
  violations: Violation[];
  /**
   * Which wording was judged.
   */
  definition_digest: Digest | null;
}
/**
 * The text behind one `definition_digest`.
 */
export interface Wording {
  rule: RuleRef;
  digest: Digest;
  description: string;
}
