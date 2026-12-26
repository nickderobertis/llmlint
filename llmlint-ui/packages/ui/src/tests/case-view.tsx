import { type ReactNode, useMemo, useState } from "react";
import { PatchExcerpt } from "../diff/patch.tsx";
import { SourceLink, SourceName } from "../rules/source.tsx";
import { SourceNotices } from "../shared/discovery.tsx";
import { formatSeconds, NOT_RECORDED } from "../shared/format.ts";
import { ALWAYS, Asked, type Dates, DatesChoice, More, RepositoryName, sinceOf, When } from "../shared/parts.tsx";
import { usePagesUntil } from "../shared/questions.ts";
import { type Column, Table } from "../shared/table.tsx";
import { cx, OwnLink, type Styled } from "../shared/ui.tsx";
import {
  caseMarks,
  type EarlierRun,
  earlierNaming,
  expectationsByRule,
  expectedText,
  namedNowhere,
  saidText,
} from "./expected.ts";
import { LintUnavailable } from "./lint-unavailable.tsx";
import { useTestCase, useTestDiff, useTestHref } from "./provider.tsx";
import { PlaceTexts } from "./rule-cases.tsx";
import type { CaseRunInSuite, TestCase } from "./types.ts";
import { AsExpected, CaseCommit, CaseLinks, CaseReason, CaseRule } from "./words.tsx";

/** The parts of a {@link CaseView} a consumer can class. */
export type CaseViewPart = "heading" | "expected" | "diff" | "runs";

/** Props of {@link CaseView}. */
export interface CaseViewProps extends Styled<CaseViewPart> {
  /** The case; asked of the provider's source by its name and repository when absent. */
  case?: TestCase;
  name?: string;
  repository?: string | null;
}

/** A case, its runs in the dates chosen, and every run, whose newest stands whichever dates those are. */
function useCaseRuns(given: TestCase | undefined, name: string | undefined, repository: string | null | undefined) {
  const [dates, setDates] = useState<{ dates: Dates; since: string | undefined }>({ dates: "90", since: undefined });
  const query = given || name === undefined ? undefined : { name, ...(repository ? { repository } : {}) };
  const asked = useTestCase(query && { ...query, ...(dates.since ? { since: dates.since } : {}) });
  // Its newest run stands whenever that was, whichever dates its list of runs is narrowed to.
  const always = useTestCase(query && { ...query, since: ALWAYS });
  const shown = given ?? asked.data;
  const runs = given ? given.runs : asked.pages.flatMap((page) => page.runs);
  const ever = given ? given.runs : always.pages.flatMap((page) => page.runs);
  // Both the run whose diff is shown and the one that named a place may be pages back.
  const [newest] = ever;
  const reached = ever.some((run) => run.lint_run !== null);
  usePagesUntil(!newest || (reached && (!namedNowhere(newest) || earlierNaming(ever) !== undefined)), always);
  // Over every date both are one question, whose failure is said once.
  const lost = always.error !== undefined && always.error !== asked.error;
  return { asked, shown, runs, ever, always, lost, dates, setDates };
}

/** One test case: what was expected of which rule, what llmlint said and why, where, and every run of it. */
export function CaseView({ case: given, name, repository, className, classNames }: CaseViewProps): ReactNode {
  const { asked, shown, runs, ever, always, lost, dates, setDates } = useCaseRuns(given, name, repository);
  const newest = ever[0];
  if (!shown) return <Asked asked={asked} what="the test case" />;
  return (
    <article className={cx("llmlint-view llmlint-case-view", className)} aria-label={`Test case ${shown.name}`}>
      {asked.error ? <Asked asked={asked} what="the test case" /> : null}
      <div className={cx("llmlint-run-heading", classNames?.heading)}>
        <RepositoryName repository={shown.repository} />
        <CaseCommit of={shown} />
        <span>{shown.subject ?? <span className="llmlint-quiet">Subject not recorded</span>}</span>
      </div>
      <SourceNotices discovery={shown.discovery} of="llmlint-test’s suite runs" />
      <ul className="llmlint-plain-list llmlint-card" aria-label="Rules">
        {shown.rules.map((rule) => (
          <li key={rule.id ?? rule.name}>
            <CaseRule rule={rule} repository={shown.repository} />{" "}
            {rule.source ? (
              <>
                <SourceName source={rule.source} /> <SourceLink source={rule.source} url={rule.url} />
              </>
            ) : (
              <span className="llmlint-quiet">Source {NOT_RECORDED.toLowerCase()}</span>
            )}
          </li>
        ))}
      </ul>
      {lost || (!newest && always.loading) ? (
        <Asked
          asked={{ ...always, data: undefined }}
          what={newest ? "this case’s earlier runs" : "this case’s newest run"}
        />
      ) : null}
      {newest ? <Newest run={newest} runs={ever} classNames={classNames} /> : null}
      <section className={cx("llmlint-card", classNames?.runs)} aria-label="Runs of this case">
        <div className="llmlint-controls">
          <h2 className="llmlint-eyebrow">Runs</h2>
          {given ? null : (
            <DatesChoice value={dates.dates} onChange={(next) => setDates({ dates: next, since: sinceOf(next) })} />
          )}
        </div>
        {runs.length > 0 ? <CaseRuns runs={runs} /> : <p className="llmlint-quiet">No runs in these dates</p>}
        <More shown={runs.length} total={shown.total} noun="run" list={given ? undefined : asked} />
      </section>
    </article>
  );
}

/** The diff behind a case’s newest run, with the places to mark in it. */
function useNewest(run: CaseRunInSuite, runs: readonly CaseRunInSuite[]) {
  const earlier: EarlierRun | undefined = namedNowhere(run) ? earlierNaming(runs) : undefined;
  // biome-ignore lint/correctness/useExhaustiveDependencies: an earlier run is told apart by when it was
  const marks = useMemo(() => caseMarks(run, earlier), [run, earlier?.timestamp]);
  // Where the newest run never reached llmlint, an earlier one of the same commit holds its diff.
  const ran = runs.find((each) => each.lint_run !== null);
  const diff = useTestDiff(ran && { suite: ran.suite, case: ran.name });
  const patch = diff.data?.document?.patch;
  return { marks, ran, diff, patch };
}

/** The newest run: what was expected and said of each rule, beside the diff with both places marked. */
function Newest({
  run,
  runs,
  classNames,
}: {
  run: CaseRunInSuite;
  runs: readonly CaseRunInSuite[];
  classNames: CaseViewProps["classNames"];
}): ReactNode {
  const { marks, ran, diff, patch } = useNewest(run, runs);
  const held = expectationsByRule(run.expectations);
  return (
    <div className="llmlint-case-newest">
      <section className={cx("llmlint-card", classNames?.expected)} aria-label="Newest run">
        <p>
          <AsExpected passed={run.passed} judged={run.lint_run !== null} />{" "}
          <span className="llmlint-quiet">
            {run.status} · <When at={run.timestamp} />
          </span>
        </p>
        <CaseReason run={run} />
        {held.map((each) => (
          <div key={each.rule.id ?? each.rule.name} className="llmlint-expectation">
            <p>
              {held.length > 1 ? <strong className="llmlint-code-text">{each.rule.name} </strong> : null}
              {expectedText(each)}; {saidText(each)}
            </p>
            {each.at.map((place) => (
              <p key={`${place.path} ${place.start.line}`} className="llmlint-quiet">
                Expected in <span className="llmlint-code-text">{place.path}</span>
              </p>
            ))}
            {each.rationales.map((rationale) => (
              <p key={rationale} className="llmlint-quiet">
                The reason should say: {rationale}
              </p>
            ))}
            {each.actual === null ? null : (
              <blockquote>{each.rationale ?? <span className="llmlint-quiet">Reason not recorded</span>}</blockquote>
            )}
            {each.reasons.map((reason) => (
              <p key={reason}>{reason}</p>
            ))}
          </div>
        ))}
        <CaseLinks suite={run.suite} name={run.name} run={run} />
      </section>
      <section className={cx("llmlint-card", classNames?.diff)} aria-label="Diff">
        {patch ? (
          <PatchExcerpt patch={patch} marks={marks} covered={EVERY} />
        ) : (
          <>
            <PlaceTexts places={held.flatMap((each) => each.at)} />
            {diff.data ? <LintUnavailable answer={diff.data} what="diff" /> : null}
            {ran && !diff.data ? <Asked asked={diff} what="the diff" /> : null}
            {ran ? null : <p className="llmlint-quiet">No run of this case reached llmlint, so no diff was recorded</p>}
          </>
        )}
      </section>
    </div>
  );
}

const EVERY = () => true;

function CaseRuns({ runs }: { runs: readonly CaseRunInSuite[] }): ReactNode {
  const hrefFor = useTestHref();
  const columns: Column<CaseRunInSuite>[] = [
    { key: "when", title: "When", cell: (run) => <When at={run.timestamp} /> },
    {
      key: "result",
      title: "Result",
      cell: (run) => (
        <>
          <AsExpected passed={run.passed} judged={run.lint_run !== null} />{" "}
          <span className="llmlint-quiet">{run.status}</span>
        </>
      ),
    },
    {
      key: "said",
      title: "What llmlint said",
      cell: (run) =>
        expectationsByRule(run.expectations).map((each) => (
          <p key={each.rule.id ?? each.rule.name}>
            {expectedText(each)}; {saidText(each)}
          </p>
        )),
    },
    { key: "took", title: "Took", cell: (run) => <span className="llmlint-quiet">{formatSeconds(run.seconds)}</span> },
    {
      key: "opens",
      title: "Opens",
      quiet: true,
      cell: (run) => (
        <span className="llmlint-links">
          <OwnLink to={hrefFor({ view: "suite", suite: run.suite })}>Suite run</OwnLink>
          <CaseLinks suite={run.suite} name={run.name} run={run} />
        </span>
      ),
    },
  ];
  return (
    <Table
      name="case-runs"
      label="Runs of this case, newest first"
      columns={columns}
      rows={runs}
      rowKey={(run) => run.suite}
      after={(run) => (run.lint_run === null || run.reason !== null ? <CaseReason run={run} /> : null)}
    />
  );
}
