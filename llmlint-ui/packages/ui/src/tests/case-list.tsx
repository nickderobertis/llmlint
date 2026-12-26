import { type ReactNode, useState } from "react";
import { Strip } from "../history/strip.tsx";
import { useSettled } from "../rules/rule-list.tsx";
import { SourceChoice, SourceNotices } from "../shared/discovery.tsx";
import { counted } from "../shared/format.ts";
import { Asked, Choice, More, RepositoryChoice, RepositoryName, When } from "../shared/parts.tsx";
import { type Column, Table } from "../shared/table.tsx";
import { cx, OwnLink, type Styled } from "../shared/ui.tsx";
import { useTestCases, useTestHref, useTestUsage } from "./provider.tsx";
import type { CaseRow, TestDiscovery, TestPageQuery } from "./types.ts";
import { AsExpected, CaseRule } from "./words.tsx";

/** Props of {@link CaseList}. */
export interface CaseListProps extends Styled<"controls" | "row"> {
  /** The cases, for a product that already holds them; asked of the provider's source when absent. */
  cases?: readonly CaseRow[];
  /** Where their runs came through. */
  discovery?: readonly TestDiscovery[];
  /** Always narrows the list, beside what a person chooses. */
  query?: TestPageQuery;
  /** Whether a person can search and narrow the list; on by default over a source. */
  controls?: boolean;
}

/** The cases a list shows, those not as expected first: those given, or a source’s as a person narrows them. */
function useCaseRows({ cases, discovery, query, controls = true }: CaseListProps) {
  const [search, setSearch] = useState("");
  const [repository, setRepository] = useState("");
  const [source, setSource] = useState("");
  const [asExpected, setAsExpected] = useState<"" | "yes" | "no">("");
  const words = useSettled(search.trim());
  const asked = useTestCases(
    cases
      ? undefined
      : {
          ...query,
          ...(words ? { search: words } : {}),
          ...(repository ? { repository } : {}),
          ...(source ? { discovered_by: source } : {}),
          ...(asExpected ? { as_expected: asExpected } : {}),
        },
  );
  const usage = useTestUsage(!cases && controls);
  const repositories = [
    ...(usage.data?.repositories.map((each) => each.repository) ?? []),
    ...asked.pages.flatMap((page) => page.rows.map((row) => row.repository)),
  ];
  const sources = discovery ?? asked.data?.discovery;
  const held = cases ?? asked.pages.flatMap((page) => page.rows);
  const rows = [...held.filter((row) => !row.passed), ...held.filter((row) => row.passed)];
  return {
    search,
    setSearch,
    repository,
    setRepository,
    source,
    setSource,
    asExpected,
    setAsExpected,
    words,
    asked,
    usage,
    repositories,
    sources,
    rows,
  };
}

/** Test cases with how each has fared, those whose newest run was not as expected first. */
export function CaseList(props: CaseListProps): ReactNode {
  const { cases, controls = true, className, classNames } = props;
  const {
    search,
    setSearch,
    repository,
    setRepository,
    source,
    setSource,
    asExpected,
    setAsExpected,
    words,
    asked,
    usage,
    repositories,
    sources,
    rows,
  } = useCaseRows(props);
  const hrefFor = useTestHref();
  const columns: Column<CaseRow>[] = [
    {
      key: "case",
      title: "Case",
      cell: (row) => (
        <OwnLink
          to={hrefFor({ view: "case", repository: row.repository, name: row.name })}
          className="llmlint-code-text"
        >
          {row.name}
        </OwnLink>
      ),
    },
    {
      key: "rule",
      title: "Rule",
      cell: (row) =>
        row.rules.map((rule) => <CaseRule key={rule.id ?? rule.name} rule={rule} repository={row.repository} />),
    },
    { key: "repository", title: "Repository", cell: (row) => <RepositoryName repository={row.repository} /> },
    {
      key: "result",
      title: "Newest run",
      cell: (row) => (
        <>
          <AsExpected passed={row.passed} /> <span className="llmlint-quiet">{row.status}</span>
        </>
      ),
    },
    {
      key: "recent",
      title: "Recent runs",
      cell: ({ recent }) => (
        <span className="llmlint-nowrap">
          <Strip
            marks={recent.map((each) => ({ outcome: each.passed ? "pass" : "fail", timestamp: each.timestamp }))}
            label={`Latest ${counted(recent.length, "run")}`}
          />{" "}
          <span className="llmlint-quiet">
            {recent.filter((each) => each.passed).length} of {recent.length}
          </span>
        </span>
      ),
    },
    { key: "when", title: "Last run", cell: (row) => <When at={row.last_run} /> },
  ];
  return (
    <div className={cx("llmlint-view llmlint-case-list", className)}>
      {!cases && controls ? (
        <div className={cx("llmlint-controls", classNames?.controls)}>
          <input
            type="search"
            className="llmlint-search"
            aria-label="Search test cases"
            placeholder="Search test cases"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
          <RepositoryChoice repositories={repositories} asked={usage} value={repository} onChange={setRepository} />
          <Choice
            label="Newest run"
            value={asExpected}
            options={[
              { value: "", text: "Every result" },
              { value: "no", text: "Not as expected" },
              { value: "yes", text: "As expected" },
            ]}
            onChange={setAsExpected}
          />
          <SourceChoice discovery={sources} value={source} onChange={setSource} />
        </div>
      ) : null}
      <SourceNotices discovery={sources} of="llmlint-test’s suite runs" />
      {!cases && (!asked.data || asked.error) ? <Asked asked={asked} what="the test cases" /> : null}
      {rows.length > 0 ? (
        <div className="llmlint-card">
          <Table
            name="cases"
            label="Test cases, those not as expected first"
            columns={columns}
            rows={rows}
            rowKey={(row) => `${row.repository} ${row.name}`}
            rowClass={classNames?.row}
            busy={asked.loading && !cases}
          />
          <More shown={rows.length} total={asked.data?.total ?? 0} noun="test case" list={cases ? undefined : asked} />
        </div>
      ) : cases || asked.data ? (
        <p className="llmlint-quiet">{words ? `No test case matches “${words}”` : "No test cases recorded"}</p>
      ) : null}
    </div>
  );
}
