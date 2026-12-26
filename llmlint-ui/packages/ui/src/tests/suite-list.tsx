import { type ReactNode, useState } from "react";
import { CameThrough, SourceChoice, SourceNotices } from "../shared/discovery.tsx";
import { formatNumber } from "../shared/format.ts";
import { Glyph } from "../shared/glyph.tsx";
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
import { cx, type Styled, useUiSettings } from "../shared/ui.tsx";
import { useTestHref, useTestSuites, useTestUsage } from "./provider.tsx";
import type { SuiteRow, TestDiscovery, TestPageQuery } from "./types.ts";

/** Props of {@link SuiteList}. */
export interface SuiteListProps extends Styled<"controls" | "row"> {
  /** The suite runs, for a product that already holds them; asked of the provider's source when absent. */
  suites?: readonly SuiteRow[];
  /** Where they came through. */
  discovery?: readonly TestDiscovery[];
  /** Always narrows the list, beside what a person chooses. */
  query?: TestPageQuery;
  /** Whether a person can narrow the list; on by default over a source. */
  controls?: boolean;
  /** The id of the one shown beside the list. */
  selected?: string | undefined;
}

/** The suite runs a list shows: those given, or a source’s as a person narrows them. */
function useSuiteRows({ suites, discovery, query, controls = true }: SuiteListProps) {
  const [repository, setRepository] = useState("");
  const [source, setSource] = useState("");
  const [dates, setDates] = useState<{ dates: Dates; since: string | undefined }>({ dates: "90", since: undefined });
  const asked = useTestSuites(
    suites
      ? undefined
      : {
          ...query,
          ...(repository ? { repository } : {}),
          ...(source ? { discovered_by: source } : {}),
          ...(dates.since ? { since: dates.since } : {}),
        },
  );
  const usage = useTestUsage(!suites && controls);
  const repositories = [
    ...(usage.data?.repositories.map((each) => each.repository) ?? []),
    ...asked.pages.flatMap((page) => page.rows.map((row) => row.repository)),
  ];
  const sources = discovery ?? asked.data?.discovery;
  const rows = suites ?? asked.pages.flatMap((page) => page.rows);
  return { repository, setRepository, source, setSource, dates, setDates, asked, usage, repositories, sources, rows };
}

/** Suite runs, each one execution of llmlint-test, newest first: where, when and how many cases answered as expected. */
export function SuiteList(props: SuiteListProps): ReactNode {
  const { suites, controls = true, selected, className, classNames } = props;
  const { repository, setRepository, source, setSource, dates, setDates, asked, usage, repositories, sources, rows } =
    useSuiteRows(props);
  const { renderLink } = useUiSettings();
  const hrefFor = useTestHref();
  return (
    <div className={cx("llmlint-view llmlint-suite-list", className)}>
      {!suites && controls ? (
        <div className={cx("llmlint-controls", classNames?.controls)}>
          <RepositoryChoice repositories={repositories} asked={usage} value={repository} onChange={setRepository} />
          <SourceChoice discovery={sources} value={source} onChange={setSource} />
          <DatesChoice value={dates.dates} onChange={(next) => setDates({ dates: next, since: sinceOf(next) })} />
        </div>
      ) : null}
      <SourceNotices discovery={sources} of="llmlint-test’s suite runs" />
      {!suites && (!asked.data || asked.error) ? <Asked asked={asked} what="the suite runs" /> : null}
      {rows.length > 0 ? (
        <div className="llmlint-card">
          <ul className="llmlint-plain-list" aria-label="Suite runs, newest first" aria-busy={asked.loading && !suites}>
            {rows.map((row) => {
              const href = hrefFor({ view: "suite", suite: row.id });
              const body = (
                <>
                  <span className="llmlint-suite-where">
                    <RepositoryName repository={row.repository} />
                    <span className="llmlint-quiet">
                      <When at={row.started} />
                    </span>
                    <CameThrough discovery={sources} name={row.discovered_by} />
                  </span>
                  <span
                    className="llmlint-outcome"
                    data-outcome={row.passed_count === row.case_count ? "pass" : "fail"}
                  >
                    <Glyph shape={row.passed_count === row.case_count ? "pass" : "fail"} />
                    {formatNumber(row.passed_count)} of {formatNumber(row.case_count)}
                    <span className="llmlint-visually-hidden"> as expected</span>
                  </span>
                </>
              );
              const className = cx("llmlint-suite-row", classNames?.row);
              return (
                <li key={row.id}>
                  {href === undefined ? (
                    <span className={className}>{body}</span>
                  ) : (
                    renderLink({
                      href,
                      className,
                      children: body,
                      "aria-current": row.id === selected ? "true" : undefined,
                    })
                  )}
                </li>
              );
            })}
          </ul>
          <More shown={rows.length} total={asked.data?.total ?? 0} noun="suite run" list={suites ? undefined : asked} />
        </div>
      ) : suites || asked.data ? (
        <p className="llmlint-quiet">No suite runs in these dates</p>
      ) : null}
    </div>
  );
}
