import { type ReactNode, useState } from "react";
import { useOverview, useRuns } from "../data/provider.tsx";
import type { Discovery, PageQuery, RunRow } from "../data/types.ts";
import { CameThrough, SourceChoice, SourceNotices } from "../shared/discovery.tsx";
import { failedText, OutcomeWord } from "../shared/outcomes.tsx";
import {
  Asked,
  type Dates,
  DatesChoice,
  More,
  RepositoryChoice,
  RepositoryName,
  sinceOf,
  When,
} from "../shared/parts.tsx";
import { type Column, Table } from "../shared/table.tsx";
import { cx, OwnLink, type Styled } from "../shared/ui.tsx";
import { ChangeFacts } from "./change.tsx";

/** What a person narrows runs to. */
export interface RunFilters {
  repository: string;
  source: string;
  dates: Dates;
  since: string | undefined;
}

/** Every run of the last 90 days. */
export const ALL_RUNS: RunFilters = { repository: "", source: "", dates: "90", since: undefined };

/** Props of {@link RunList}. */
export interface RunListProps extends Styled<"controls" | "row"> {
  /** The runs, for a product that already holds them; asked of the provider's source when absent. */
  runs?: readonly RunRow[];
  /** Where those runs came through. */
  discovery?: readonly Discovery[];
  /** Always narrows the list, beside what a person chooses. */
  query?: PageQuery;
  /** Whether a person can narrow the list; on by default over a source. */
  controls?: boolean;
  /** What it is narrowed to, for a page that keeps that itself. */
  filters?: RunFilters;
  onFiltersChange?: (filters: RunFilters) => void;
}

/** The runs a list shows: those given, or a source’s as a person narrows them. */
function useRunRows({ runs, discovery, query, controls = true, filters: given, onFiltersChange }: RunListProps) {
  const [own, setOwn] = useState(ALL_RUNS);
  const filters = given ?? own;
  const change = (part: Partial<RunFilters>) => (onFiltersChange ?? setOwn)({ ...filters, ...part });
  const asked = useRuns(
    runs
      ? undefined
      : {
          ...query,
          ...(filters.repository ? { repository: filters.repository } : {}),
          ...(filters.source ? { discovered_by: filters.source } : {}),
          ...(filters.since ? { since: filters.since } : {}),
        },
  );
  const repositories = useOverview(runs || !controls ? undefined : {});
  const sources = discovery ?? asked.data?.discovery;
  const rows = runs ?? asked.pages.flatMap((page) => page.rows);
  return { filters, change, asked, repositories, sources, rows };
}

/** Runs across repositories, newest first: when, where, on what diff and how each came out. */
export function RunList(props: RunListProps): ReactNode {
  const { runs, controls = true, className, classNames } = props;
  const { filters, change, asked, repositories, sources, rows } = useRunRows(props);
  return (
    <div className={cx("llmlint-view llmlint-run-list", className)}>
      {!runs && controls ? (
        <div className={cx("llmlint-controls", classNames?.controls)}>
          <RepositoryChoice
            repositories={repositories.data?.repositories.map((each) => each.repository) ?? []}
            asked={repositories}
            value={filters.repository}
            onChange={(repository) => change({ repository })}
          />
          <SourceChoice discovery={sources} value={filters.source} onChange={(source) => change({ source })} />
          <DatesChoice value={filters.dates} onChange={(dates) => change({ dates, since: sinceOf(dates) })} />
        </div>
      ) : null}
      <SourceNotices discovery={sources} of="llmlint’s runs" />
      {!runs && (!asked.data || asked.error) ? <Asked asked={asked} what="the runs" /> : null}
      {rows.length > 0 ? (
        <div className="llmlint-card">
          <Table
            name="runs"
            label="Runs, newest first"
            columns={columnsOf(sources)}
            rows={rows}
            rowKey={(row) => row.id}
            rowClass={classNames?.row}
            busy={asked.loading && !runs}
          />
          <More shown={rows.length} total={asked.data?.total ?? 0} noun="run" list={runs ? undefined : asked} />
        </div>
      ) : runs || asked.data ? (
        <p className="llmlint-quiet">No runs in these dates</p>
      ) : null}
    </div>
  );
}

const columnsOf = (sources: readonly Discovery[] | undefined): Column<RunRow>[] => [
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
        <CameThrough discovery={sources} name={row.discovered_by} />
      </>
    ),
  },
  {
    key: "judged",
    title: "Diff",
    cell: (row) => <ChangeFacts diff={row.diff} run={row.id} recorded={row.recorded} />,
  },
  { key: "outcome", title: "Result", cell: (row) => <RunResult counts={row.counts} /> },
];

/** How a run came out in a few words: the worst of its outcomes, and how many failed. */
export function RunResult({ counts }: { counts: RunRow["counts"] }): ReactNode {
  const worst = counts.fail > 0 ? "fail" : counts.errored > 0 ? "errored" : "pass";
  return (
    <>
      {counts.pass + counts.fail + counts.errored > 0 ? <OutcomeWord outcome={worst} /> : null}{" "}
      <span className="llmlint-quiet llmlint-nowrap">{failedText(counts)}</span>
    </>
  );
}
