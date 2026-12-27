import { createHash } from "node:crypto";
import type {
  Conversation,
  DiffFacts,
  HistoryDiff,
  HistoryRun,
  Outcome,
  RuleDefinition,
  RuleOutcome,
  RuleSet,
  Source,
  Violation,
} from "@llmlint/sdk/types";
import type { CaseRun, Expectation, Place, RuleEvaluation, RuleRef, TestSuite, Verdict } from "@llmlint/test-sdk/types";

const HOST = "github.example.com";

/** The time in every made-up history. */
export const NOW = "2026-07-06T15:00:00Z";
const DAY = 24 * 60 * 60 * 1000;

/** The moment `days` before {@link NOW}. */
export const daysAgo = (days: number) => `${new Date(Date.parse(NOW) - days * DAY).toISOString().slice(0, 19)}Z`;

/** `acme/storefront` as documents name it. */
export const repo = (name: string) => `${HOST}/acme/${name}`;

/** A commit's id, the same for the same words. */
export const commit = (words: string) => createHash("sha1").update(words).digest("hex");
const digest = (words: string) => createHash("sha256").update(words).digest("hex");

/** The rule set several repositories share. */
export const SHARED: Source = {
  id: `${repo("shared-rules")}/rules/shared.yml`,
  kind: "plugin",
  repository: repo("shared-rules"),
  path: "rules/shared.yml",
  ref: "v2.1.0",
  version: "2.1.0",
  pin: "2",
  url: `https://${repo("shared-rules")}/blob/v2.1.0/rules/shared.yml`,
};

/** A repository's own rules. */
export function ownRules(name: string): Source {
  const ref = commit(`${name} rules`);
  return {
    id: `${repo(name)}/llmlint.yml`,
    kind: "file",
    repository: repo(name),
    path: "llmlint.yml",
    ref,
    version: null,
    pin: null,
    url: `https://${repo(name)}/blob/${ref}/llmlint.yml`,
  };
}

/** A rule of `source`. */
export function rule(
  source: Source,
  name: string,
  description: string,
  line: number,
  rest: Partial<RuleDefinition> = {},
): RuleDefinition {
  return {
    id: `${source.id}#${name}`,
    name,
    description,
    agent: "default",
    judges: 1,
    files: { include: ["**/*"], exclude: [] },
    relevance: true,
    rationale: true,
    require_line_attribution: true,
    source,
    line,
    url: source.url && `${source.url}#L${line}`,
    overrides: [],
    digest: digest(description),
    ...rest,
  };
}

/** Some lines of a diff, each with its marker, starting at a line of each side. */
export interface HunkSpec {
  before: number;
  after: number;
  section?: string;
  lines: string[];
}

/** One file of a unified diff, its counts worked out. */
export function filePatch(path: string, ...hunks: HunkSpec[]): string {
  const body = hunks.map(({ before, after, section, lines }) => {
    const old = lines.filter((line) => !line.startsWith("+")).length;
    const now = lines.filter((line) => !line.startsWith("-")).length;
    return `@@ -${before},${old} +${after},${now} @@${section ? ` ${section}` : ""}\n${lines.join("\n")}\n`;
  });
  const ids = `${commit(`${path} before`).slice(0, 7)}..${commit(`${path} after`).slice(0, 7)}`;
  return `diff --git a/${path} b/${path}\nindex ${ids} 100644\n--- a/${path}\n+++ b/${path}\n${body.join("")}`;
}

/** The facts a run records of a patch of made-up commits. */
export function diffFacts(repository: string, words: string, patch: string): DiffFacts {
  const [base, head] = [commit(`${words} base`), commit(`${words} head`)];
  const files = patch
    .split(/^(?=diff --git )/m)
    .filter(Boolean)
    .map((file) => {
      const lines = file.split("\n").slice(4);
      return {
        path: /^\+\+\+ b\/(.*)$/m.exec(file)?.[1] ?? "",
        added: lines.filter((line) => line.startsWith("+")).length,
        removed: lines.filter((line) => line.startsWith("-")).length,
      };
    });
  return {
    base,
    head,
    base_url: `https://${repository}/commit/${base}`,
    head_url: `https://${repository}/commit/${head}`,
    compare_url: `https://${repository}/compare/${base}...${head}`,
    files,
    patch: true,
  };
}

/** What came of one rule. */
export function outcome(
  of: RuleDefinition,
  result: Outcome,
  rationale: string | null = null,
  rest: Partial<RuleOutcome> = {},
): RuleOutcome {
  const judged = result === "pass" || result === "fail" || result === "not_relevant";
  return {
    rule_id: of.id,
    outcome: result,
    rationale,
    votes: judged ? { total: 1, hold: result === "pass" ? 1 : 0 } : null,
    judges: [],
    violations: [],
    skip_reason: result === "skipped" ? "no-files" : null,
    conversations: judged || result === "errored" ? [0] : [],
    ...rest,
  };
}

export const violation = (file: string, line: number, message: string, end_line: number | null = null): Violation => ({
  file,
  line,
  end_line,
  message,
});

export function conversation(
  rules: readonly RuleDefinition[],
  state: Conversation["state"] = "recorded",
): Conversation {
  const recorded = state === "recorded";
  return {
    rules: rules.map((each) => each.id),
    harness: "claude-code",
    model: recorded ? "example-model" : null,
    session: recorded ? "5d0c1a52-0000-4000-8000-0000000000aa" : null,
    project: null,
    history_dir: null,
    history_ids: [],
    state,
  };
}

/** A run and its diff, complete from what is given. */
export function run(given: {
  id: string;
  timestamp: string;
  repository: string;
  rules: RuleDefinition[];
  outcomes: RuleOutcome[];
  patch?: string;
  rest?: Partial<HistoryRun>;
}): { run: HistoryRun; diff: HistoryDiff } {
  const { id, timestamp, repository, rules, outcomes, patch, rest } = given;
  const counts = { pass: 0, fail: 0, not_relevant: 0, skipped: 0, ignored: 0, errored: 0 };
  for (const each of outcomes) counts[each.outcome] += 1;
  const diff = patch === undefined ? null : diffFacts(repository, id, patch);
  const sources = [...new Map(rules.map((each) => [each.source.id, each.source])).values()];
  const rule_set: RuleSet = {
    schema_version: 1,
    repository,
    sources,
    agents: [{ name: "default", framing: "" }],
    rules,
  };
  return {
    run: {
      schema_version: 1,
      id,
      timestamp,
      command: "lint",
      llmlint_version: "0.5.0",
      exit_code: counts.fail > 0 ? 1 : 0,
      repository,
      directory: `/srv/example/${repository.split("/").at(-1)}`,
      counts,
      diff,
      labels: {},
      harness_labels: {},
      recorded: "full",
      discovered_by: "local",
      rule_set,
      outcomes,
      errors: [],
      conversations: [conversation(rules)],
      ...rest,
    },
    diff: { schema_version: 1, run: id, diff, patch: patch ?? null, unavailable: null },
  };
}

/** A rule as llmlint-test names it. */
export const ref = ({ id, name, source, url }: RuleDefinition): RuleRef => ({ id, name, source, url });

/** Whole lines, or with columns a range of characters, of a commit's change. */
export function place(
  path: string,
  start: number | [number, number],
  end: number | [number, number] = start,
  text = "",
  side: Place["side"] = "after",
): Place {
  const at = (where: number | [number, number]) =>
    typeof where === "number" ? { line: where, column: null } : { line: where[0], column: where[1] };
  return { path, start: at(start), end: at(end), side, text };
}

/** What a case expects of one rule, and what llmlint said. */
export function expects(
  of: RuleDefinition,
  verdict: Verdict,
  given: {
    at?: Place;
    /** Whether llmlint's answer was about `at`. */
    placed?: boolean;
    rationale?: string;
    said: Verdict | null;
    why?: string;
    violations?: Violation[];
    cited?: Place[];
  },
): Expectation[] {
  const { at, placed = given.said === verdict, rationale, said, why = null, violations = [], cited = [] } = given;
  const decided = said !== null;
  const common = { rule: ref(of), actual: said, rationale: why, violations, reason: null, cited: [] };
  return [
    { ...common, kind: "result", expected: verdict, met: decided ? said === verdict : null },
    ...(at ? [{ ...common, kind: "at" as const, expected: at, met: decided ? placed : null, cited }] : []),
    ...(rationale
      ? [{ ...common, kind: "rationale" as const, expected: rationale, met: decided ? said === verdict : null }]
      : []),
  ];
}

/** One case of a suite run: as expected when every expectation held. */
export function caseRun(name: string, expectations: Expectation[], rest: Partial<CaseRun> = {}): CaseRun {
  const passed = expectations.length > 0 && expectations.every((each) => each.met === true);
  const id = commit(name);
  return {
    name,
    subject: `Change for ${name}`,
    commit: id,
    base: commit(`${name} base`),
    pull_request: null,
    url: `https://${repo("storefront")}/commit/${id}`,
    status: passed ? "passed" : "failed",
    reason: null,
    passed,
    seconds: 41,
    lint_run: `lint-${name}`,
    conversations: [
      { index: 0, rules: expectations.flatMap((each) => each.rule.id ?? []), state: "recorded" as const },
    ],
    expectations,
    ...rest,
  };
}

/** One suite run of `cases`. */
export function suite(
  id: string,
  started: string,
  repository: string,
  cases: CaseRun[],
  rest: Partial<TestSuite> = {},
): TestSuite {
  return {
    schema_version: 1,
    id,
    started,
    finished: `${new Date(Date.parse(started) + 134_000).toISOString().slice(0, 19)}Z`,
    repository,
    directory: `/srv/example/${repository.split("/").at(-1)}`,
    tool_version: "0.3.0",
    llmlint_version: "0.5.0",
    harness_labels: {},
    case_count: cases.length,
    passed_count: cases.filter((each) => each.passed).length,
    discovered_by: "local",
    cases,
    ...rest,
  };
}

/** Every time those suite runs judged a rule. */
export function evaluationsOf(suites: readonly TestSuite[], rules: readonly RuleDefinition[]): RuleEvaluation[] {
  const digests = new Map(rules.map((each) => [each.id, each.digest]));
  return suites.flatMap(({ id, started, repository, cases }) =>
    cases.flatMap(({ name, commit: of, url, expectations }) =>
      expectations.flatMap(({ kind, rule: judged, actual, rationale, violations }) =>
        kind === "result" && actual !== null
          ? [
              {
                rule: judged,
                suite: id,
                case: name,
                timestamp: started,
                repository,
                commit: of,
                url,
                files: ["src/cart/CartRow.tsx"],
                outcome: actual,
                rationale,
                violations,
                definition_digest: digests.get(judged.id ?? "") ?? null,
              },
            ]
          : [],
      ),
    ),
  );
}
