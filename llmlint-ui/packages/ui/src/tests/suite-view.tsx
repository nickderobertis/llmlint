import type { ReactNode } from "react";
import { otherSources, sourceText } from "../shared/discovery.tsx";
import { formatNumber, formatSeconds, NOT_RECORDED } from "../shared/format.ts";
import { Glyph, type Shape } from "../shared/glyph.tsx";
import { Asked, RepositoryName, When } from "../shared/parts.tsx";
import { type Column, Table } from "../shared/table.tsx";
import { cx, OwnLink, type Styled } from "../shared/ui.tsx";
import { expectationsByRule, expectedText, saidText } from "./expected.ts";
import { useTestHref, useTestSuite } from "./provider.tsx";
import type { CaseRun, TestDiscovery, TestSuite } from "./types.ts";
import { AsExpected, CaseCommit, CaseLinks, CaseReason, CaseRule } from "./words.tsx";

/** The parts of a {@link SuiteView} a consumer can class. */
export type SuiteViewPart = "heading" | "result" | "cases";

/** Props of {@link SuiteView}. */
export interface SuiteViewProps extends Styled<SuiteViewPart> {
  /** The suite run; asked of the provider's source by `id` when absent. */
  suite?: TestSuite;
  /** The suite run's id. */
  id?: string;
  /** The sources suite runs come through; with more than one, it names its own. */
  discovery?: readonly TestDiscovery[] | undefined;
}

/** How long a suite run took, its cases with those not as expected first, and how many of each kind there are. */
function summaryOf(shown: TestSuite) {
  const took = shown.finished === null ? null : (Date.parse(shown.finished) - Date.parse(shown.started)) / 1000;
  const cases = [...shown.cases.filter((each) => !each.passed), ...shown.cases.filter((each) => each.passed)];
  const unjudged = shown.cases.filter((each) => !each.passed && each.lint_run === null).length;
  const counts: { shape: Shape; text: string; count: number }[] = [
    { shape: "fail", text: "Not as expected", count: shown.case_count - shown.passed_count - unjudged },
    { shape: "errored", text: "No lint run", count: unjudged },
    { shape: "pass", text: "As expected", count: shown.passed_count },
  ];
  return { took, cases, counts };
}

/** One execution of llmlint-test: when and where it ran, and its cases, those not as expected first. */
export function SuiteView({ suite, id, discovery, className, classNames }: SuiteViewProps): ReactNode {
  const asked = useTestSuite(suite ? undefined : id);
  const shown = suite ?? asked.data;
  if (!shown) return <Asked asked={asked} what="the suite run" />;
  const { took, cases, counts } = summaryOf(shown);
  let before = 0;
  return (
    <article className={cx("llmlint-view llmlint-suite", className)} aria-label="Suite run">
      {asked.error ? <Asked asked={asked} what="the suite run" /> : null}
      <p className={cx("llmlint-run-heading", classNames?.heading)}>
        <strong>
          <RepositoryName repository={shown.repository} />
        </strong>
        <When at={shown.started} />
        <span className="llmlint-quiet">{took === null ? "Never finished" : formatSeconds(took)}</span>
        <span className="llmlint-quiet">
          llmlint-test {shown.tool_version}, llmlint {shown.llmlint_version ?? NOT_RECORDED.toLowerCase()}
        </span>
        {shown.directory ? <span className="llmlint-quiet llmlint-code-text">in {shown.directory}</span> : null}
        {otherSources(discovery).length > 0 || shown.discovered_by !== "local" ? (
          <span className="llmlint-quiet">From {sourceText(shown.discovered_by)}</span>
        ) : null}
      </p>
      <section className={cx("llmlint-card", classNames?.result)} aria-label="Result">
        <p className="llmlint-result">
          <strong>
            {formatNumber(shown.passed_count)} of {formatNumber(shown.case_count)} cases as expected
          </strong>
        </p>
        <svg className="llmlint-bar" aria-hidden="true" width="100%" height="22">
          {counts.map(({ shape, count }) => {
            const start = before;
            before += count;
            const share = (part: number) => `${shown.case_count > 0 ? (part / shown.case_count) * 100 : 0}%`;
            return count > 0 ? (
              <rect
                key={shape}
                data-outcome={shape}
                fill="currentColor"
                x={share(start)}
                width={share(count)}
                height="22"
              />
            ) : null;
          })}
        </svg>
        <ul className="llmlint-counts" aria-label="Cases">
          {counts.map(({ shape, text, count }) => (
            <li key={shape} className="llmlint-outcome" data-outcome={shape}>
              <Glyph shape={shape} />
              <b>{formatNumber(count)}</b> {text}
            </li>
          ))}
        </ul>
      </section>
      <section className={cx("llmlint-card", classNames?.cases)} aria-label="Cases">
        {cases.length > 0 ? <SuiteCases suite={shown} cases={cases} /> : <p>It ran no case</p>}
      </section>
    </article>
  );
}

function SuiteCases({ suite, cases }: { suite: TestSuite; cases: readonly CaseRun[] }): ReactNode {
  const hrefFor = useTestHref();
  const columns: Column<CaseRun>[] = [
    {
      key: "case",
      title: "Case and rule",
      cell: (run) => (
        <>
          <OwnLink
            to={hrefFor({ view: "case", repository: suite.repository, name: run.name })}
            className="llmlint-code-text"
          >
            {run.name}
          </OwnLink>
          {expectationsByRule(run.expectations).map(({ rule }) => (
            <CaseRule key={rule.id ?? rule.name} rule={rule} repository={suite.repository} />
          ))}
        </>
      ),
    },
    { key: "commit", title: "Commit", cell: (run) => <CaseCommit of={run} /> },
    {
      key: "said",
      title: "Expected and said",
      cell: (run) =>
        expectationsByRule(run.expectations).map((each) => (
          <p key={each.rule.id ?? each.rule.name}>
            {expectedText(each)}; {saidText(each)}
          </p>
        )),
    },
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
      key: "opens",
      title: "Opens",
      quiet: true,
      cell: (run) => <CaseLinks suite={suite.id} name={run.name} run={run} />,
    },
  ];
  return (
    <Table
      name="suite-cases"
      label="Cases of this suite run, those not as expected first"
      columns={columns}
      rows={cases}
      rowKey={(run) => run.name}
      after={(run) => {
        const diff = hrefFor({ view: "lint-run", suite: suite.id, case: run.name, part: "diff" });
        if (run.lint_run === null || run.reason !== null) return <CaseReason run={run} />;
        if (run.passed) return null;
        return (
          <p className="llmlint-case-reason">
            {expectationsByRule(run.expectations)
              .filter((each) => !each.met)
              .map((each) => each.rationale ?? "Reason not recorded")
              .join(" ")}{" "}
            {diff === undefined ? null : (
              <OwnLink to={diff} label={`Whole diff of ${run.name}`}>
                Whole diff
              </OwnLink>
            )}
          </p>
        );
      }}
    />
  );
}
