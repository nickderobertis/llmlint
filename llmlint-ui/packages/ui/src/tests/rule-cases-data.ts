import { expectationsByRule, type RuleExpectations } from "./expected.ts";
import type { CaseRow, CaseRun, LlmlintTestDataSource } from "./types.ts";

/** A case that expects something of one rule, as its newest run has it. */
export interface RuleCase {
  row: CaseRow;
  /** The suite run that ran it last. */
  suite: string;
  run: CaseRun;
  expected: RuleExpectations;
}

/**
 * Every case of `rule` with its expectations, those that say most first and the newest where they
 * tie. The list of cases holds no expectation; the few suite runs that ran them last hold them all.
 */
export async function gatherRuleCases(
  source: LlmlintTestDataSource,
  rule: string,
  signal: AbortSignal | undefined,
): Promise<{ cases: RuleCase[] }> {
  const options = signal ? { signal } : {};
  const rows: CaseRow[] = [];
  let cursor: string | undefined;
  do {
    const page = await source.cases({ rule, ...(cursor === undefined ? {} : { cursor }) }, options);
    rows.push(...page.rows.filter((row) => row.rules.some((each) => each.id === rule)));
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  const newest = (row: CaseRow) => row.recent.at(-1)?.suite;
  const suites = new Map(
    await Promise.all(
      [...new Set(rows.flatMap((row) => newest(row) ?? []))].map(
        async (id) => [id, await source.suite({ id }, options)] as const,
      ),
    ),
  );
  const cases = rows.flatMap((row): RuleCase[] => {
    const suite = suites.get(newest(row) ?? "");
    const run = suite?.cases.find((each) => each.name === row.name);
    const expected = expectationsByRule(run?.expectations ?? []).find((each) => each.rule.id === rule);
    return suite && run && expected ? [{ row, suite: suite.id, run, expected }] : [];
  });
  const says = ({ expected }: RuleCase) => Number(expected.at.length > 0) + Number(expected.rationales.length > 0);
  cases.sort((a, b) => says(b) - says(a) || Date.parse(b.row.last_run) - Date.parse(a.row.last_run));
  return { cases };
}
