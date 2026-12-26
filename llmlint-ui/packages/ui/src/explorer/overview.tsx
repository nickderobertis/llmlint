import type { ReactNode } from "react";
import { useLinks, useOverview, useRules, useRuns } from "../data/provider.tsx";
import type { RepositoryOverview, RuleRow, RunRow } from "../data/types.ts";
import { sourceName } from "../rules/source.tsx";
import { RunResult } from "../runs/run-list.tsx";
import { CameThrough, SourceNotices } from "../shared/discovery.tsx";
import { counted, formatNumber } from "../shared/format.ts";
import { Glyph } from "../shared/glyph.tsx";
import { Asked, type Dates, DatesChoice, RepositoryName, sinceOf, When } from "../shared/parts.tsx";
import { useEveryPage } from "../shared/questions.ts";
import { type Column, Table } from "../shared/table.tsx";
import { OwnLink } from "../shared/ui.tsx";

/** What the overview covers. */
export interface OverviewDates {
  dates: Dates;
  since: string | undefined;
}

const MOST = 6;

/** The overview’s questions, the rules that failed most among them. */
function useOverviewParts(dates: OverviewDates) {
  const since = dates.since ? { since: dates.since } : {};
  const overview = useOverview(since);
  const runs = useRuns({ ...since, limit: MOST });
  // Only rules that failed can have failed most; every one of them is read, since pages come in
  // no order of failures.
  const failed = useRules({ ...since, outcome: "fail" });
  useEveryPage(failed);
  const most = failed.pages
    .flatMap((page) => page.rows)
    .filter((row) => row.counts.fail > 0)
    .sort((a, b) => b.counts.fail - a.counts.fail)
    .slice(0, MOST);
  const links = useLinks([overview, runs, failed].some((asked) => asked.links === "unavailable"));
  return { overview, runs, failed, most, links };
}

/** Real work across repositories: each with what fails there now, the rules that failed most and the latest runs. */
export function Overview({
  dates,
  onDatesChange,
}: {
  dates: OverviewDates;
  onDatesChange: (dates: OverviewDates) => void;
}): ReactNode {
  const { overview, runs, failed, most, links } = useOverviewParts(dates);
  const { data } = overview;
  return (
    <div className="llmlint-view llmlint-overview">
      <div className="llmlint-controls">
        <DatesChoice value={dates.dates} onChange={(next) => onDatesChange({ dates: next, since: sinceOf(next) })} />
      </div>
      {links.data?.state === "unavailable" ? (
        <p className="llmlint-notices">
          Nothing here links to its source: {links.data.reason ?? "no reason was given"}
          {links.data.needs ? `. Links need onevcs ${links.data.needs} or later` : ""}
          {links.data.found ? `, and ${links.data.found} is installed` : ""}.
        </p>
      ) : null}
      <SourceNotices discovery={data?.discovery} of="llmlint’s runs" />
      {!data || overview.error ? <Asked asked={overview} what="the overview" /> : null}
      {data ? (
        <section className="llmlint-card" aria-label="Repositories">
          <h2 className="llmlint-eyebrow">Repositories</h2>
          <p className="llmlint-quiet">
            {counted(data.totals.runs, "run")}, {counted(data.totals.rules, "rule")},{" "}
            {formatNumber(data.totals.failing_rules)} failing now
          </p>
          {data.repositories.length > 0 ? (
            <Table
              name="repositories"
              label="Repositories"
              columns={REPOSITORIES}
              rows={data.repositories}
              rowKey={(row) => `${row.repository} ${row.directory}`}
            />
          ) : (
            <p>No runs recorded</p>
          )}
        </section>
      ) : null}
      <div className="llmlint-overview-columns">
        <section className="llmlint-card" aria-label="Rules that failed most">
          <h2 className="llmlint-eyebrow">Rules that failed most</h2>
          {failed.error || !failed.data ? <Asked asked={failed} what="the rules" /> : null}
          {most.length > 0 ? <FailedMost rows={most} /> : failed.data ? <p>None failed in these dates</p> : null}
        </section>
        <section className="llmlint-card" aria-label="Latest runs">
          <h2 className="llmlint-eyebrow">Latest runs</h2>
          {runs.error || !runs.data ? <Asked asked={runs} what="the runs" /> : null}
          {runs.data && runs.data.rows.length > 0 ? (
            <Table
              name="latest"
              label="Latest runs"
              columns={latest(runs.data.discovery)}
              rows={runs.data.rows}
              rowKey={(row) => row.id}
            />
          ) : runs.data ? (
            <p>No runs in these dates</p>
          ) : null}
        </section>
      </div>
    </div>
  );
}

const REPOSITORIES: Column<RepositoryOverview>[] = [
  {
    key: "repository",
    title: "Repository",
    cell: (row) => (
      <>
        <RepositoryName repository={row.repository} />
        {row.repository === null && row.directory ? (
          <span className="llmlint-quiet llmlint-code-text"> {row.directory}</span>
        ) : null}
      </>
    ),
  },
  { key: "runs", title: "Runs", cell: (row) => formatNumber(row.runs) },
  { key: "rules", title: "Rules", cell: (row) => formatNumber(row.rules) },
  {
    key: "failing",
    title: "Failing now",
    cell: (row) => (
      <span className="llmlint-outcome" data-outcome={row.failing_rules > 0 ? "fail" : "pass"}>
        <Glyph shape={row.failing_rules > 0 ? "fail" : "pass"} />
        {row.failing_rules > 0 ? formatNumber(row.failing_rules) : "None"}
      </span>
    ),
  },
  { key: "when", title: "Last run", cell: (row) => <When at={row.last_run} /> },
];

const latest = (discovery: Parameters<typeof CameThrough>[0]["discovery"]): Column<RunRow>[] => [
  {
    key: "when",
    title: "When",
    cell: (row) => (
      <OwnLink to={{ view: "run", run: row.id }}>
        <When at={row.timestamp} />
      </OwnLink>
    ),
  },
  {
    key: "repository",
    title: "Repository",
    cell: (row) => (
      <>
        <RepositoryName repository={row.repository} />
        <CameThrough discovery={discovery} name={row.discovered_by} />
      </>
    ),
  },
  { key: "outcome", title: "Result", cell: (row) => <RunResult counts={row.counts} /> },
];

function FailedMost({ rows }: { rows: readonly RuleRow[] }): ReactNode {
  const top = Math.max(...rows.map((row) => row.counts.fail));
  return (
    <ol className="llmlint-plain-list llmlint-failed-most">
      {rows.map(({ definition, counts }) => (
        <li key={definition.id}>
          <span>
            <OwnLink to={{ view: "rule", rule: definition.id }} className="llmlint-code-text">
              {definition.name}
            </OwnLink>
            <span className="llmlint-quiet">{sourceName(definition.source)}</span>
          </span>
          <svg className="llmlint-space" data-outcome="fail" width="100%" height="14" aria-hidden="true">
            <rect width={`${(counts.fail / top) * 100}%`} height="14" rx="3" fill="currentColor" />
          </svg>
          <span className="llmlint-nowrap">
            {formatNumber(counts.fail)} of {formatNumber(counts.fail + counts.pass)}
            <span className="llmlint-visually-hidden"> failed</span>
          </span>
        </li>
      ))}
    </ol>
  );
}
