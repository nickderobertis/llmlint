import { type ReactNode, useEffect, useState } from "react";
import { useOverview, useRules } from "../data/provider.tsx";
import type { Discovery, PageQuery, RuleRow } from "../data/types.ts";
import { Strip } from "../history/strip.tsx";
import { SourceChoice, SourceNotices } from "../shared/discovery.tsx";
import { counted, formatNumber } from "../shared/format.ts";
import { Asked, type Dates, DatesChoice, More, RepositoryChoice, sinceOf, When } from "../shared/parts.tsx";
import { type Column, Table } from "../shared/table.tsx";
import { cx, OwnLink, type Styled } from "../shared/ui.tsx";
import { repositoriesText } from "./card.tsx";
import { groupBySource } from "./rule-set.tsx";
import { SourceLink, SourceName } from "./source.tsx";

/** What a person narrows rules to. */
export interface RuleFilters {
  search: string;
  repository: string;
  source: string;
  dates: Dates;
  since: string | undefined;
}

/** Every rule, with how each fared in the last 90 days. */
export const ALL_RULES: RuleFilters = { search: "", repository: "", source: "", dates: "90", since: undefined };

/** Props of {@link RuleList}. */
export interface RuleListProps extends Styled<"controls" | "group" | "heading" | "row"> {
  /** The rules, for a product that already holds them; asked of the provider's source when absent. */
  rules?: readonly RuleRow[];
  /** Where their evaluations came through. */
  discovery?: readonly Discovery[];
  /** Always narrows the list, beside what a person chooses. */
  query?: PageQuery;
  /** Whether a person can search and narrow the list; on by default over a source. */
  controls?: boolean;
  /** What it is narrowed to, for a page that keeps that itself. */
  filters?: RuleFilters;
  onFiltersChange?: (filters: RuleFilters) => void;
}

/** The rules a list shows: those given, or a source’s as a person narrows them. */
function useRuleRows({ rules, discovery, query, controls = true, filters: given, onFiltersChange }: RuleListProps) {
  const [own, setOwn] = useState(ALL_RULES);
  const filters = given ?? own;
  const change = (part: Partial<RuleFilters>) => (onFiltersChange ?? setOwn)({ ...filters, ...part });
  const search = useSettled(filters.search.trim());
  const asked = useRules(
    rules
      ? undefined
      : {
          ...query,
          ...(search ? { search } : {}),
          ...(filters.repository ? { repository: filters.repository } : {}),
          ...(filters.source ? { discovered_by: filters.source } : {}),
          ...(filters.since ? { since: filters.since } : {}),
        },
  );
  const repositories = useOverview(rules || !controls ? undefined : {});
  const sources = discovery ?? asked.data?.discovery;
  const rows = rules ?? asked.pages.flatMap((page) => page.rows);
  const groups = groupBySource(rows, (row) => row.definition);
  return { filters, change, search, asked, repositories, sources, rows, groups };
}

/** Rules with how each has fared, under the rule set each comes from. */
export function RuleList(props: RuleListProps): ReactNode {
  const { rules, controls = true, className, classNames } = props;
  const { filters, change, search, asked, repositories, sources, rows, groups } = useRuleRows(props);
  return (
    <div className={cx("llmlint-view llmlint-rule-list", className)}>
      {!rules && controls ? (
        <div className={cx("llmlint-controls", classNames?.controls)}>
          <input
            type="search"
            className="llmlint-search"
            aria-label="Search rules"
            placeholder="Search rules"
            value={filters.search}
            onChange={(event) => change({ search: event.target.value })}
          />
          <RepositoryChoice
            repositories={[
              ...(repositories.data?.repositories.map((each) => each.repository) ?? []),
              // A repository whose rules no run has judged is known by them alone.
              ...rows.flatMap((row) => row.repositories),
            ]}
            asked={repositories}
            value={filters.repository}
            onChange={(repository) => change({ repository })}
          />
          <SourceChoice discovery={sources} value={filters.source} onChange={(source) => change({ source })} />
          <DatesChoice value={filters.dates} onChange={(dates) => change({ dates, since: sinceOf(dates) })} />
        </div>
      ) : null}
      <SourceNotices discovery={sources} of="llmlint’s runs" />
      {!rules && (!asked.data || asked.error) ? <Asked asked={asked} what="the rules" /> : null}
      {groups.length > 0 ? (
        <div className="llmlint-card">
          {groups.map(({ source, rows: held }) => (
            <section key={source.id} className={cx("llmlint-rule-group", classNames?.group)}>
              <h2 className={cx("llmlint-group-heading", classNames?.heading)}>
                <SourceName source={source} />
              </h2>
              <Table
                name="rules"
                label={`Rules from ${source.id}`}
                columns={COLUMNS}
                rows={held}
                rowKey={(row) => row.definition.id}
                rowClass={classNames?.row}
                busy={asked.loading && !rules}
              />
            </section>
          ))}
          <More shown={rows.length} total={asked.data?.total ?? 0} noun="rule" list={rules ? undefined : asked} />
        </div>
      ) : rules || asked.data ? (
        <p className="llmlint-quiet">{search ? `No rule matches “${search}”` : "No rules recorded"}</p>
      ) : null}
    </div>
  );
}

const COLUMNS: Column<RuleRow>[] = [
  {
    key: "rule",
    title: "Rule",
    cell: ({ definition, repositories }) => (
      <>
        <OwnLink to={{ view: "rule", rule: definition.id }} className="llmlint-code-text llmlint-rule-name">
          {definition.name}
        </OwnLink>
        {repositories.length > 0 ? (
          <span className="llmlint-quiet llmlint-rule-used" title={repositories.join(", ")}>
            in {repositoriesText(repositories.map((each) => each.split("/").slice(1).join("/") || each))}
          </span>
        ) : null}
      </>
    ),
  },
  {
    key: "asks",
    title: "What it asks",
    cell: ({ definition }) => <span className="llmlint-quiet llmlint-rule-asks">{definition.description}</span>,
  },
  {
    key: "recent",
    title: "Recent outcomes",
    cell: ({ recent }) =>
      recent.length > 0 ? (
        <Strip marks={recent} label={`Latest ${counted(recent.length, "evaluation")}`} />
      ) : (
        <span className="llmlint-quiet">None yet</span>
      ),
  },
  {
    key: "failed",
    title: "Failed",
    cell: ({ counts }) =>
      counts.pass + counts.fail > 0 ? (
        <span className="llmlint-nowrap">
          {formatNumber(counts.fail)} of {formatNumber(counts.pass + counts.fail)}
          <span className="llmlint-visually-hidden"> failed</span>
        </span>
      ) : (
        <span className="llmlint-quiet">None judged</span>
      ),
  },
  {
    key: "judged",
    title: "Last judged",
    cell: ({ last_evaluated }) =>
      last_evaluated ? <When at={last_evaluated} /> : <span className="llmlint-quiet">Never judged</span>,
  },
  {
    key: "definition",
    title: "Definition",
    cell: ({ definition }) => <SourceLink source={definition.source} line={definition.line} url={definition.url} />,
  },
];

/** `value` once a person has stopped changing it for a moment. */
export function useSettled(value: string, ms = 250): string {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), ms);
    return () => clearTimeout(timer);
  }, [value, ms]);
  return settled;
}
