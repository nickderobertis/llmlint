import { type ReactNode, useId, useState } from "react";
import type { Counts, Outcome, RuleVersion, Violation } from "../data/types.ts";
import { counted, formatDay, NOT_RECORDED } from "../shared/format.ts";
import { failedText, OutcomeCounts, OutcomeHint, OutcomeWord, totalOf } from "../shared/outcomes.tsx";
import { More, RepositoryName, When } from "../shared/parts.tsx";
import type { LoadedPages } from "../shared/questions.ts";
import { type Column, Table } from "../shared/table.tsx";
import { cx, type Styled } from "../shared/ui.tsx";
import { OutcomeStrip } from "./strip.tsx";

/** The parts of a rule's history a consumer can class. */
export type HistoryPart = "summary" | "strip" | "list" | "row";

/** One evaluation as a history shows it, whoever asked for it. */
export interface HistoryRow {
  key: string;
  timestamp: string;
  repository: string | null;
  outcome: Outcome;
  rationale: string | null;
  violations: readonly Violation[];
  definition_digest: string | null;
  /** What was judged. */
  judged: ReactNode;
  /** Where its run opens. */
  opens: ReactNode;
}

/** `file:line`, as far as it was recorded. */
export function placeText({ file, line, end_line }: Violation): string {
  if (file === null) return "Place not recorded";
  if (line === null) return file;
  return `${file}:${line}${end_line !== null && end_line > line ? `–${end_line}` : ""}`;
}

/** The rows judged by another wording than the same repository's evaluation before them. */
export function changedRows(rows: readonly HistoryRow[]): ReadonlySet<string> {
  const changed = new Set<string>();
  const newer = new Map<string, HistoryRow>();
  for (const row of rows) {
    if (row.repository === null) continue;
    const later = newer.get(row.repository);
    const known = later?.definition_digest && row.definition_digest;
    if (later && known && later.definition_digest !== row.definition_digest) changed.add(later.key);
    newer.set(row.repository, row);
  }
  return changed;
}

/** How a rule has come out over time: its counts, a strip of the newest evaluations and the list behind it. */
export function HistoryView({
  label,
  rows,
  counts,
  versions,
  total,
  list,
  controls,
  notices,
  className,
  classNames,
}: Styled<HistoryPart> & {
  label: string;
  /** Newest first. */
  rows: readonly HistoryRow[];
  counts: Counts;
  versions: readonly RuleVersion[];
  total: number;
  list: LoadedPages<unknown> | undefined;
  controls?: ReactNode;
  notices?: ReactNode;
}): ReactNode {
  const changed = changedRows(rows);
  const [opened, setOpened] = useState<string>();
  const id = useId();
  const wordings = new Map(versions.map((version) => [version.digest, version]));
  const columns: Column<HistoryRow>[] = [
    { key: "when", title: "When", cell: (row) => <When at={row.timestamp} /> },
    { key: "repository", title: "Repository", cell: (row) => <RepositoryName repository={row.repository} /> },
    { key: "judged", title: "Diff", cell: (row) => row.judged },
    { key: "outcome", title: "Outcome", cell: (row) => <OutcomeWord outcome={row.outcome} /> },
    {
      key: "why",
      title: "Why",
      cell: (row) => (
        <>
          {row.rationale ?? <span className="llmlint-quiet">{NOT_RECORDED}</span>}
          {row.violations.length > 0 ? (
            <span className="llmlint-quiet llmlint-code-text llmlint-places">
              {row.violations.map(placeText).join(", ")}
            </span>
          ) : null}
        </>
      ),
    },
    {
      key: "wording",
      title: "Wording",
      cell: (row) => {
        const wording = row.definition_digest ? wordings.get(row.definition_digest) : undefined;
        if (!wording) return <span className="llmlint-quiet">{NOT_RECORDED}</span>;
        const open = opened === row.key;
        return (
          <>
            <button
              type="button"
              className="llmlint-link"
              aria-expanded={open}
              aria-controls={open ? `${id} ${row.key}` : undefined}
              aria-label={`Wording of ${formatDay(wording.first_seen)}`}
              onClick={() => setOpened(open ? undefined : row.key)}
              suppressHydrationWarning
            >
              {formatDay(wording.first_seen)}
            </button>
            {changed.has(row.key) ? <span className="llmlint-pill">Changed</span> : null}
          </>
        );
      },
    },
    { key: "opens", title: "Run", quiet: true, cell: (row) => row.opens },
  ];
  return (
    <section className={cx("llmlint-view llmlint-history", className)} aria-label={label}>
      {controls ? <div className="llmlint-controls">{controls}</div> : null}
      {notices}
      <div className={cx("llmlint-card", classNames?.summary)}>
        <p className="llmlint-result">
          <span>
            <strong>{failedText(counts)}</strong> <OutcomeHint />
          </span>
          <span className="llmlint-quiet">{counted(totalOf(counts), "evaluation")}</span>
        </p>
        <OutcomeStrip evaluations={rows} total={total} className={classNames?.strip} />
        <OutcomeCounts counts={counts} />
      </div>
      {rows.length > 0 ? (
        <div className={cx("llmlint-card", classNames?.list)}>
          <Table
            name="history"
            label={`${label}, newest first`}
            columns={columns}
            rows={rows}
            rowKey={(row) => row.key}
            rowClass={classNames?.row}
            busy={list?.loading}
            after={(row) => {
              const wording = opened === row.key && row.definition_digest && wordings.get(row.definition_digest);
              return wording ? (
                <blockquote id={`${id} ${row.key}`} className="llmlint-wording">
                  {wording.description}
                </blockquote>
              ) : null;
            }}
          />
          <More shown={rows.length} total={total} noun="evaluation" list={list} />
        </div>
      ) : null}
    </section>
  );
}
