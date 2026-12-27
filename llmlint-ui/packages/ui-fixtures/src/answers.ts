import type {
  Counts,
  Evaluation,
  HistoryRun,
  Outcome,
  RepositoryOverview,
  RuleDefinition,
  RuleRow,
  RuleVersion,
  RunRow,
} from "@llmlint/sdk/types";
import type { CaseRow, CaseRun, SuiteRow, TestSuite } from "@llmlint/test-sdk/types";
import { caseKey, type FixtureHistory, type FixtureTests } from "./history.ts";

/** A question refused, as the server words it. */
export class Refusal extends Error {
  readonly status: number;
  readonly code: string;
  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

const DAY = 24 * 60 * 60 * 1000;
const LIST_FILTERS = [
  "repository",
  "discovered_by",
  "source",
  "rule",
  "outcome",
  "label",
  "session",
  "search",
  "since",
  "until",
  "sort",
  "cursor",
  "limit",
];
const TEST_FILTERS = [
  "repository",
  "discovered_by",
  "rule",
  "status",
  "as_expected",
  "search",
  "since",
  "until",
  "sort",
  "cursor",
  "limit",
];

type Query = Readonly<Record<string, string>>;

/** Whether `value` is a moment there is, as RFC 3339 in UTC. */
const isMoment = (value: unknown) =>
  typeof value === "string" &&
  /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(value) &&
  !Number.isNaN(Date.parse(value)) &&
  new Date(value).toISOString().startsWith(value.slice(0, 19));

/** What the filters of more than free text may hold. */
const VALUES: Record<string, (value: string) => boolean> = {
  since: isMoment,
  until: isMoment,
  outcome: (value) => Object.hasOwn(none(), value),
  as_expected: (value) => value === "yes" || value === "no",
  limit: (value) => /^[1-9]\d{0,5}$/.test(value),
  index: (value) => /^\d{1,6}$/.test(value),
};

/** The parameters of a question, each one the route takes and each needed one there. */
function queryOf(parameters: URLSearchParams, taken: readonly string[], needed: readonly string[] = []): Query {
  const query: Record<string, string> = {};
  for (const [name, value] of parameters) {
    if (!taken.includes(name) && !needed.includes(name)) throw new Refusal(400, "bad-query", `unknown filter ${name}`);
    query[name] = value;
  }
  for (const name of needed) if (!query[name]) throw new Refusal(400, "bad-query", `${name} is needed`);
  for (const [name, holds] of Object.entries(VALUES)) {
    const value = query[name];
    if (value !== undefined && !holds(value)) throw new Refusal(400, "bad-query", `${name} cannot be ${value}`);
  }
  return query;
}

function within(now: string, query: Query): (timestamp: string) => boolean {
  const from = query.since ? Date.parse(query.since) : Date.parse(now) - 90 * DAY;
  const to = query.until ? Date.parse(query.until) : Number.POSITIVE_INFINITY;
  return (timestamp) => Date.parse(timestamp) >= from && Date.parse(timestamp) <= to;
}

function page<Row>(rows: readonly Row[], query: Query, size: number) {
  const from = query.cursor === undefined ? 0 : Number(/^after-(\d+)$/.exec(query.cursor)?.[1] ?? Number.NaN);
  if (!Number.isSafeInteger(from))
    throw new Refusal(400, "bad-cursor", `the cursor ${query.cursor} is not one of this list's`);
  const to = from + Number(query.limit ?? size);
  return { rows: rows.slice(from, to), next_cursor: to < rows.length ? `after-${to}` : null, total: rows.length };
}

function none(): Counts {
  return { pass: 0, fail: 0, not_relevant: 0, skipped: 0, ignored: 0, errored: 0 };
}

function countsOf(rows: readonly { outcome: Outcome }[]): Counts {
  const counts = none();
  for (const { outcome } of rows) counts[outcome] += 1;
  return counts;
}

const newestFirst = <Row extends { timestamp: string }>(rows: readonly Row[]) =>
  [...rows].sort((a, b) => Date.parse(b.timestamp) - Date.parse(a.timestamp));

/** One rule of one run. */
interface Judged {
  run: HistoryRun;
  rule: RuleDefinition;
  evaluation: Evaluation;
}

function judgedIn(run: HistoryRun): Judged[] {
  const rules = new Map(run.rule_set?.rules.map((rule) => [rule.id, rule]));
  return run.outcomes.flatMap((outcome) => {
    const rule = rules.get(outcome.rule_id);
    if (!rule) return [];
    const { id, timestamp, repository, diff } = run;
    const { rationale, violations } = outcome;
    const evaluation = {
      run: id,
      timestamp,
      repository,
      diff,
      outcome: outcome.outcome,
      rationale,
      violations,
      definition_digest: rule.digest,
    };
    return [{ run, rule, evaluation }];
  });
}

/** The wordings of `evaluations` (newest first), newest first. */
function versionsOf(
  evaluations: readonly { timestamp: string; digest: string | null; description: string }[],
): RuleVersion[] {
  const versions = new Map<string, RuleVersion>();
  for (const { digest, description, timestamp } of evaluations) {
    if (digest === null) continue;
    const held = versions.get(digest);
    versions.set(digest, { digest, description, last_seen: held?.last_seen ?? timestamp, first_seen: timestamp });
  }
  return [...versions.values()].sort((a, b) => Date.parse(b.first_seen) - Date.parse(a.first_seen));
}

/** What llmlint's routes answer. */
export function llmlintAnswer(history: FixtureHistory, route: string, parameters: URLSearchParams): object | undefined {
  const { discovery } = history;
  const through = (query: Query) => (run: { repository: string | null; discovered_by: string; timestamp: string }) =>
    (!query.repository || run.repository === query.repository) &&
    (!query.discovered_by || run.discovered_by === query.discovered_by) &&
    within(history.now, query)(run.timestamp);
  const known = (id: string) => {
    const run = history.runs.find((each) => each.id === id);
    if (!run) throw new Refusal(404, "not-found", `no run ${id} is recorded`);
    return run;
  };
  switch (route) {
    case "/overview": {
      const query = queryOf(parameters, ["repository", "discovered_by", "since", "until"]);
      const covered = newestFirst(history.runs.filter(through(query)));
      const inside = new Set(covered);
      const repositories = new Map<string, HistoryRun[]>();
      for (const run of newestFirst(history.runs)) {
        const key = run.repository ?? "";
        const held = repositories.get(key) ?? [];
        repositories.set(key, inside.has(run) ? [...held, run] : held);
      }
      const rows = [...repositories].map(([repository, runs]): RepositoryOverview => {
        const latest = new Map<string, Outcome>();
        for (const { rule_id, outcome } of runs.flatMap((run) => run.outcomes)) {
          if (!latest.has(rule_id)) latest.set(rule_id, outcome);
        }
        return {
          repository: repository || null,
          directory: runs[0]?.directory ?? null,
          runs: runs.length,
          rules: latest.size,
          failing_rules: [...latest.values()].filter((outcome) => outcome === "fail").length,
          last_run: runs[0]?.timestamp ?? null,
        };
      });
      const latest = new Map<string, Outcome>();
      for (const { rule_id, outcome } of covered.flatMap((run) => run.outcomes)) {
        if (!latest.has(rule_id)) latest.set(rule_id, outcome);
      }
      return {
        schema_version: 1,
        discovery,
        repositories: rows,
        totals: {
          runs: covered.length,
          rules: latest.size,
          failing_rules: [...latest.values()].filter((outcome) => outcome === "fail").length,
        },
      };
    }
    case "/runs": {
      const query = queryOf(parameters, LIST_FILTERS);
      const rows = newestFirst(history.runs.filter(through(query)))
        .filter((run) => !query.rule || run.outcomes.some((each) => each.rule_id === query.rule))
        .map((run): RunRow => {
          const { schema_version, rule_set, outcomes, errors, conversations, ...row } = run;
          return row;
        });
      return { schema_version: 1, discovery, ...page(rows, query, 50) };
    }
    case "/run":
      return known(queryOf(parameters, [], ["id"]).id ?? "");
    case "/diff": {
      const run = known(queryOf(parameters, [], ["run"]).run ?? "");
      return (
        history.diffs[run.id] ?? {
          schema_version: 1,
          run: run.id,
          diff: run.diff,
          patch: null,
          unavailable: run.diff ? "not-recorded" : null,
        }
      );
    }
    case "/conversation": {
      const query = queryOf(parameters, [], ["run", "index"]);
      const run = known(query.run ?? "");
      const index = Number(query.index);
      const conversation = run.conversations[index];
      if (!conversation) throw new Refusal(404, "not-found", `run ${run.id} holds no conversation ${query.index}`);
      return (
        history.conversations[run.id]?.[index] ?? {
          schema_version: 1,
          run: run.id,
          index,
          conversation,
          records: null,
          unavailable: conversation.state === "not-recorded" ? "not-recorded" : "missing",
        }
      );
    }
    case "/rules": {
      const query = queryOf(parameters, LIST_FILTERS);
      const all = newestFirst(history.runs).flatMap(judgedIn);
      const covered = new Set(history.runs.filter(through(query)));
      const rules = new Map<string, { definition: RuleDefinition; repositories: Set<string>; judged: Judged[] }>();
      for (const { definition, repositories } of history.declared) {
        rules.set(definition.id, { definition, repositories: new Set(repositories), judged: [] });
      }
      const seen = new Set<string>();
      for (const judged of all) {
        const { rule, run } = judged;
        const held = rules.get(rule.id) ?? { definition: rule, repositories: new Set<string>(), judged: [] };
        if (!seen.has(rule.id)) held.definition = rule;
        seen.add(rule.id);
        if (run.repository) held.repositories.add(run.repository);
        if (covered.has(run)) held.judged.push(judged);
        rules.set(rule.id, held);
      }
      const words = query.search?.toLowerCase() ?? "";
      const held = [...rules.values()].filter(
        ({ definition, repositories, judged }) =>
          (!query.rule || definition.id === query.rule) &&
          (!query.source || definition.source.id === query.source) &&
          (!query.repository || repositories.has(query.repository)) &&
          (!query.discovered_by || judged.length > 0) &&
          (!query.outcome || judged.some((each) => each.evaluation.outcome === query.outcome)) &&
          `${definition.name}\n${definition.description}`.toLowerCase().includes(words),
      );
      const failed = (one: { judged: Judged[] }) =>
        one.judged.filter((each) => each.evaluation.outcome === "fail").length;
      held.sort(
        (a, b) =>
          (query.sort === "failed" ? failed(b) - failed(a) : 0) || a.definition.id.localeCompare(b.definition.id),
      );
      const rows = held.map(({ definition, repositories, judged }): RuleRow => {
        const evaluations = judged.map((each) => each.evaluation);
        return {
          definition,
          repositories: [...repositories],
          counts: countsOf(evaluations),
          last_evaluated: evaluations[0]?.timestamp ?? null,
          last_failed: evaluations.find((each) => each.outcome === "fail")?.timestamp ?? null,
          recent: evaluations
            .slice(0, 20)
            .reverse()
            .map(({ run, timestamp, outcome }) => ({ run, timestamp, outcome })),
        };
      });
      const sources = new Map(
        rows.map((row) => [
          row.definition.source.id,
          {
            source: row.definition.source,
            rules: rows.filter((each) => each.definition.source.id === row.definition.source.id).length,
            counts: none(),
          },
        ]),
      );
      return { schema_version: 1, discovery, sources: [...sources.values()], ...page(rows, query, 50) };
    }
    case "/rule": {
      const query = queryOf(parameters, LIST_FILTERS, ["id"]);
      const all = newestFirst(history.runs)
        .flatMap(judgedIn)
        .filter((each) => each.rule.id === query.id);
      const definition = all[0]?.rule ?? history.declared.find((each) => each.definition.id === query.id)?.definition;
      if (!definition) throw new Refusal(404, "not-found", `no rule ${query.id} is recorded`);
      const covered = all
        .filter((each) => through(query)(each.run))
        .map((each) => each.evaluation)
        .filter((each) => !query.outcome || each.outcome === query.outcome);
      const { rows, ...rest } = page(covered, query, 100);
      return {
        schema_version: 1,
        discovery,
        definition,
        versions: versionsOf(
          all.map(({ rule, evaluation }) => ({
            timestamp: evaluation.timestamp,
            digest: rule.digest,
            description: rule.description,
          })),
        ),
        counts: countsOf(covered),
        evaluations: rows,
        ...rest,
      };
    }
    case "/usage": {
      queryOf(parameters, []);
      const local = history.runs.filter((run) => run.discovered_by === "local");
      return {
        schema_version: 1,
        directory: "/srv/example/home/.local/share/llmlint/history",
        ...usageOf(
          local,
          (run) => run.timestamp,
          bytesOf,
          (repository, runs, bytes) => ({ repository, runs, bytes }),
        ),
        runs: local.length,
        diff_bytes: local.length * 512,
        discovered: otherBytes(discovery),
      };
    }
    default:
      return undefined;
  }
}

/** What one run takes on the made-up disk. */
export const bytesOf = () => 79_000;
export const suiteBytesOf = (suite: TestSuite) => 4_000 + suite.cases.length * 60_000;

const otherBytes = (discovery: FixtureHistory["discovery"]) =>
  discovery.filter(({ name }) => name !== "local").map(({ name }, index) => ({ name, bytes: 20_480 - index * 8_192 }));

function usageOf<Run extends { repository: string | null }, Row>(
  runs: readonly Run[],
  when: (run: Run) => string,
  bytes: (run: Run) => number,
  rowOf: (repository: string | null, runs: number, bytes: number) => Row,
) {
  const sum = (some: readonly Run[]) => some.reduce((total, run) => total + bytes(run), 0);
  const times = runs.map(when).sort((a, b) => Date.parse(a) - Date.parse(b));
  const repositories = [...new Set(runs.map((run) => run.repository))].map((repository) => {
    const own = runs.filter((run) => run.repository === repository);
    return { row: rowOf(repository, own.length, sum(own)), bytes: sum(own) };
  });
  repositories.sort((a, b) => b.bytes - a.bytes);
  return {
    bytes: sum(runs),
    oldest: times[0] ?? null,
    newest: times.at(-1) ?? null,
    repositories: repositories.map(({ row }) => row),
  };
}

/** How long before its suite's end a case's run is counted from. */
const suiteTime = (suite: TestSuite) => ({ ...suite, timestamp: suite.started });

function caseRows(tests: FixtureTests): (CaseRow & { runs: { suite: TestSuite; run: CaseRun }[] })[] {
  const cases = new Map<string, { suite: TestSuite; run: CaseRun }[]>();
  for (const suite of newestFirst(tests.suites.map(suiteTime))) {
    for (const run of suite.cases) {
      const key = `${suite.repository}\n${run.name}`;
      cases.set(key, [...(cases.get(key) ?? []), { suite, run }]);
    }
  }
  const rows = [...cases.values()].flatMap((runs) => {
    const [newest] = runs;
    if (!newest) return [];
    const { suite, run } = newest;
    const rules = new Map(run.expectations.map(({ rule }) => [rule.id ?? rule.name, rule]));
    return [
      {
        name: run.name,
        repository: suite.repository,
        subject: run.subject,
        commit: run.commit,
        base: run.base,
        pull_request: run.pull_request,
        url: run.url,
        rules: [...rules.values()],
        status: run.status,
        passed: run.passed,
        last_run: suite.started,
        recent: runs
          .slice(0, 20)
          .reverse()
          .map((each) => ({
            suite: each.suite.id,
            timestamp: each.suite.started,
            status: each.run.status,
            passed: each.run.passed,
          })),
        runs,
      },
    ];
  });
  return rows.sort((a, b) => Number(a.passed) - Number(b.passed) || a.name.localeCompare(b.name));
}

/** What llmlint-test's routes answer. */
export function testAnswer(history: FixtureHistory, route: string, parameters: URLSearchParams): object | undefined {
  const { tests } = history;
  if (route === "/tests") {
    if (!tests) return { state: "absent", version: null, needs: null };
    return { state: tests.state, version: tests.version, needs: tests.needs };
  }
  if (tests?.state !== "available") throw new Refusal(404, "not-found", "llmlint-test is not there to ask");
  const { discovery } = tests;
  const through = (query: Query) => (suite: TestSuite) =>
    (!query.repository || suite.repository === query.repository) &&
    (!query.discovered_by || suite.discovered_by === query.discovered_by) &&
    within(history.now, query)(suite.started);
  const lintOf = (what: "run" | "diff" | "conversation") => {
    const query = queryOf(parameters, [], what === "conversation" ? ["suite", "case", "index"] : ["suite", "case"]);
    const suite = tests.suites.find((each) => each.id === query.suite);
    const run = suite?.cases.find((each) => each.name === query.case);
    if (!run) throw new Refusal(404, "not-found", `suite run ${query.suite} ran no case ${query.case}`);
    const lint = tests.lint[caseKey(query.suite ?? "", query.case ?? "")];
    const given = {
      run: what === "run" ? (lint?.run ?? null) : null,
      diff: what === "diff" ? (lint?.diff ?? null) : null,
      conversation: what === "conversation" ? (lint?.conversations?.[Number(query.index)] ?? null) : null,
    };
    const unavailable = lint?.unavailable ?? (run.lint_run === null ? "no-lint-run" : "missing");
    const held = !lint?.unavailable && given[what] !== null;
    return {
      schema_version: 1,
      suite: query.suite,
      case: query.case,
      what,
      ...(held ? given : { run: null, diff: null, conversation: null }),
      unavailable: held ? null : unavailable,
      needs: lint?.needs ?? null,
    };
  };
  switch (route) {
    case "/tests/suites": {
      const query = queryOf(parameters, TEST_FILTERS);
      const rows = newestFirst(tests.suites.map(suiteTime))
        .filter(through(query))
        .map(({ schema_version, cases, timestamp, ...row }): SuiteRow => row);
      return { schema_version: 1, discovery, ...page(rows, query, 20) };
    }
    case "/tests/suite": {
      const { id } = queryOf(parameters, [], ["id"]);
      const suite = tests.suites.find((each) => each.id === id);
      if (!suite) throw new Refusal(404, "not-found", `no suite run ${id} is recorded`);
      return suite;
    }
    case "/tests/cases": {
      const query = queryOf(parameters, TEST_FILTERS);
      const words = query.search?.toLowerCase() ?? "";
      const rows = caseRows(tests)
        .filter(
          (row) =>
            (!query.repository || row.repository === query.repository) &&
            (!query.rule || row.rules.some((rule) => rule.id === query.rule)) &&
            (!query.as_expected || row.passed === (query.as_expected === "yes")) &&
            (!query.discovered_by || row.runs.some(({ suite }) => suite.discovered_by === query.discovered_by)) &&
            `${row.name}\n${row.subject}`.toLowerCase().includes(words),
        )
        .map(({ runs, ...row }) => row);
      return { schema_version: 1, discovery, ...page(rows, query, 50) };
    }
    case "/tests/case": {
      const query = queryOf(parameters, TEST_FILTERS, ["name"]);
      const row = caseRows(tests).find(
        (each) => each.name === query.name && (!query.repository || each.repository === query.repository),
      );
      if (!row) throw new Refusal(404, "not-found", `no case ${query.name} is recorded`);
      const { runs, ...facts } = row;
      const covered = runs
        .filter(({ suite }) => through({ ...query, repository: "" })(suite))
        .map(({ suite, run }) => ({ suite: suite.id, timestamp: suite.started, ...run }));
      const { rows, ...rest } = page(covered, query, 20);
      return { schema_version: 1, discovery, ...facts, runs: rows, ...rest };
    }
    case "/tests/evaluations": {
      const query = queryOf(parameters, TEST_FILTERS, ["rule"]);
      const all = newestFirst(tests.evaluations.filter((each) => each.rule.id === query.rule));
      const covered = all.filter((each) => {
        const suite = tests.suites.find((held) => held.id === each.suite);
        const passed = suite?.cases.find((run) => run.name === each.case)?.passed;
        return suite && through(query)(suite) && (!query.as_expected || passed === (query.as_expected === "yes"));
      });
      const { rows, ...rest } = page(covered, query, 100);
      const wording = new Map(tests.wordings.map((each) => [each.digest, each.description]));
      return {
        schema_version: 1,
        discovery,
        rule: all[0]?.rule ?? { id: query.rule, name: query.rule?.split("#")[1] ?? "", source: null, url: null },
        versions: versionsOf(
          all.map((each) => ({
            timestamp: each.timestamp,
            digest: each.definition_digest,
            description: wording.get(each.definition_digest ?? "") ?? "",
          })),
        ),
        counts: countsOf(covered),
        evaluations: rows.map(({ rule, ...evaluation }) => evaluation),
        ...rest,
      };
    }
    case "/tests/run":
      return lintOf("run");
    case "/tests/diff":
      return lintOf("diff");
    case "/tests/conversation":
      return lintOf("conversation");
    case "/tests/usage": {
      queryOf(parameters, []);
      const local = tests.suites.filter((suite) => suite.discovered_by === "local");
      return {
        schema_version: 1,
        directory: "/srv/example/home/.local/share/llmlint-test/history",
        ...usageOf(
          local,
          (suite) => suite.started,
          suiteBytesOf,
          (repository, suites, bytes) => ({
            repository,
            suites,
            bytes,
          }),
        ),
        suites: local.length,
        lint_bytes: local.reduce((sum, suite) => sum + suite.cases.length * 60_000, 0),
        discovered: otherBytes(discovery),
      };
    }
    default:
      return undefined;
  }
}

/** Removes the runs a prune names, or only counts them, and answers its document. */
export function prune(history: FixtureHistory, route: "/prune" | "/tests/prune", body: unknown): object {
  if (typeof body !== "object" || body === null) throw new Refusal(400, "bad-query", "a prune is a JSON object");
  const asked: Record<string, unknown> = { ...body };
  for (const name of Object.keys(asked)) {
    if (!["before", "keep", "repository", "apply"].includes(name)) {
      throw new Refusal(400, "bad-query", `unknown member ${name}`);
    }
  }
  const { before, keep, repository, apply } = asked;
  if (typeof apply !== "boolean") throw new Refusal(400, "bad-query", "apply is true or false");
  if (before === undefined && keep === undefined) throw new Refusal(400, "bad-query", "before or keep is needed");
  if (before !== undefined && !isMoment(before)) throw new Refusal(400, "bad-query", "before is a moment");
  if (keep !== undefined && !(Number.isSafeInteger(keep) && Number(keep) >= 0)) {
    throw new Refusal(400, "bad-query", "keep is a whole number");
  }
  if (repository !== undefined && typeof repository !== "string") {
    throw new Refusal(400, "bad-query", "repository is a name");
  }
  const old = <Run extends { repository: string | null; discovered_by: string }>(
    runs: readonly Run[],
    when: (run: Run) => string,
  ) => {
    const own = runs
      .filter((run) => run.discovered_by === "local" && (repository === undefined || run.repository === repository))
      .sort((a, b) => Date.parse(when(b)) - Date.parse(when(a)));
    return own.filter(
      (run, index) =>
        (typeof before !== "string" || Date.parse(when(run)) < Date.parse(before)) &&
        (typeof keep !== "number" || index >= keep),
    );
  };
  if (route === "/prune") {
    const going = new Set(old(history.runs, (run) => run.timestamp));
    if (apply) history.runs = history.runs.filter((run) => !going.has(run));
    return { schema_version: 1, runs: going.size, bytes: going.size * bytesOf(), applied: apply };
  }
  const { tests } = history;
  if (!tests) throw new Refusal(404, "not-found", "llmlint-test is not there to ask");
  const going = new Set(old(tests.suites, (suite) => suite.started));
  const bytes = [...going].reduce((sum, suite) => sum + suiteBytesOf(suite), 0);
  const runs = [...going].flatMap((suite) => suite.cases).filter((run) => run.lint_run !== null).length;
  if (apply) tests.suites = tests.suites.filter((suite) => !going.has(suite));
  return { schema_version: 1, suites: going.size, runs, bytes, applied: apply };
}
