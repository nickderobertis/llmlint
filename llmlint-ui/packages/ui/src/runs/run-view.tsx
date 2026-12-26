import { type ReactNode, useCallback, useMemo, useRef, useState } from "react";
import { useRun, useRunDiff } from "../data/provider.tsx";
import type { Counts, Discovery, HistoryDiff, HistoryRun, RuleOutcome } from "../data/types.ts";
import { type DiffFocus, filesText } from "../diff/file.tsx";
import type { DiffMark } from "../diff/marks.ts";
import { parsePatch } from "../diff/parse.ts";
import { isShown } from "../diff/patch.tsx";
import { groupBySource } from "../rules/rule-set.tsx";
import { SourceLink, sourceName, versionText } from "../rules/source.tsx";
import { otherSources, sourceText } from "../shared/discovery.tsx";
import { counted, listed } from "../shared/format.ts";
import { useWidth } from "../shared/measure.ts";
import {
  countOutcomes,
  failedText,
  OUTCOME_TEXT,
  OUTCOMES,
  OutcomeCounts,
  OutcomeHint,
  OutcomeWord,
} from "../shared/outcomes.tsx";
import { Asked, RepositoryName, When } from "../shared/parts.tsx";
import { cx, OwnLink, type Styled } from "../shared/ui.tsx";
import { Commit } from "./change.tsx";
import { DiffView, pathIn } from "./diff-view.tsx";
import { OutcomeBar } from "./outcome-bar.tsx";
import { Conversations, type MarkedRules, nameInId, OutcomeList, Reason } from "./outcome-list.tsx";

/** The parts of a {@link RunView} a consumer can class. */
export type RunViewPart = "heading" | "result" | "failures" | "diff" | "ruleSet";

/** Props of {@link RunView}. */
export interface RunViewProps extends Styled<RunViewPart> {
  /** The run; asked of the provider's source by `id` when absent. */
  run?: HistoryRun | undefined;
  /** Its diff; asked of the provider's source when absent. */
  diff?: HistoryDiff | undefined;
  /** The run's id. */
  id?: string | undefined;
  /** How many failures to show first, with a link that shows the rest in place; every one when
   * absent. A whole number of at least 1. */
  initialFailures?: number | undefined;
  /** Where the full run opens. In a narrow width the diff is then one line of the heading that
   * leads there; without it the diff stands under the failures. */
  fullRunHref?: string | undefined;
  /** Rules to point out, such as those one conversation judged. */
  marked?: MarkedRules | undefined;
  /** The line of the diff to show. */
  focus?: DiffFocus | undefined;
  /** The sources history comes through; with more than one, the run names its own. */
  discovery?: readonly Discovery[] | undefined;
}

/** The diff stands beside the failures from this width up. */
const BESIDE = 900;

/** One run: how it came out, its failures and why, the diff they are in, and the rules it ran with. */
export function RunView({ run, id, ...rest }: RunViewProps): ReactNode {
  const { initialFailures } = rest;
  if (initialFailures !== undefined && (!Number.isInteger(initialFailures) || initialFailures < 1)) {
    throw new RangeError(`RunView's initialFailures must be a whole number of at least 1, not ${initialFailures}`);
  }
  const asked = useRun(run ? undefined : id);
  const shown = run ?? asked.data;
  return (
    <>
      {!run && (!shown || asked.error) ? <Asked asked={asked} what="the run" /> : null}
      {shown ? <Run run={shown} {...rest} /> : null}
    </>
  );
}

/** What of a run needs a person: its failures, then what no judge settled or a comment set aside. */
const NOTABLE = ["fail", "errored", "ignored"] as const;

/** What of a run is shown in the width it has: its failures as far as unfolded, its diff and where each failure stands in it. */
function useRunParts({
  run,
  diff,
  initialFailures,
  fullRunHref,
  focus,
}: Omit<RunViewProps, "run"> & { run: HistoryRun }) {
  const [root, width] = useWidth<HTMLElement>();
  const beside = width !== undefined && width >= BESIDE;
  const inline = beside || fullRunHref === undefined;
  const [every, setEvery] = useState(false);
  const showEvery = () => setEvery(true);
  const [chosen, setPlace] = useState<DiffFocus>();
  const place = chosen ?? focus;
  const asked = useRunDiff(diff || !run.diff || !inline ? undefined : run.id);
  const held = diff ?? asked.data;
  const files = useMemo(() => (held?.patch ? parsePatch(held.patch) : undefined), [held]);
  const notable = NOTABLE.flatMap((outcome) => run.outcomes.filter((each) => each.outcome === outcome));
  const failures = notable.filter((each) => each.outcome === "fail");
  const cut = !every && initialFailures !== undefined && failures.length > initialFailures;
  const shown = cut ? failures.slice(0, initialFailures) : notable;
  const names = useMemo(() => new Map(run.rule_set?.rules.map((rule) => [rule.id, rule.name])), [run]);
  const marks = useMemo(() => marksOf(run.outcomes, names), [run, names]);
  const hasPlace = useCallback(
    ({ path, line }: DiffFocus) => {
      if (!run.diff) return false;
      const end = { line, column: null };
      const mark: DiffMark = { path: pathIn(run, path), start: end, end, tone: "fail", title: "" };
      // Until its text is here, a file of the diff is as much as is known.
      return files ? isShown(files, mark) : run.diff.patch && run.diff.files.some((file) => file.path === mark.path);
    },
    [run, files],
  );
  return { root, beside, inline, asked, held, notable, shown, cut, showEvery, marks, hasPlace, place, setPlace };
}

function Run({
  run,
  diff,
  initialFailures,
  fullRunHref,
  marked,
  focus: given,
  discovery,
  className,
  classNames,
}: Omit<RunViewProps, "run" | "id"> & { run: HistoryRun }): ReactNode {
  const { root, beside, inline, asked, held, notable, shown, cut, showEvery, marks, hasPlace, place, setPlace } =
    useRunParts({ run, diff, initialFailures, fullRunHref, focus: given });
  const ruleSet = useRef<HTMLElement>(null);
  const sources = run.rule_set ? groupBySource(run.rule_set.rules, (rule) => rule).length : 0;
  return (
    <article
      ref={root}
      className={cx("llmlint-view llmlint-run", className)}
      aria-label="Run"
      data-beside={beside ? "" : undefined}
    >
      <p className={cx("llmlint-run-heading", classNames?.heading)}>
        <strong>
          <RepositoryName repository={run.repository} />
        </strong>
        <When at={run.timestamp} />
        {run.diff ? <Commit diff={run.diff} /> : null}
        {otherSources(discovery).length > 0 || run.discovered_by !== "local" ? (
          <span className="llmlint-quiet">From {sourceText(run.discovered_by)}</span>
        ) : null}
        {!inline && run.diff ? <OwnLink to={fullRunHref}>Diff: {filesText(run.diff.files)}</OwnLink> : null}
        {fullRunHref === undefined ? null : <OwnLink to={fullRunHref}>Open run</OwnLink>}
      </p>
      {run.recorded === "outcomes-only" ? (
        <p className="llmlint-quiet">
          An older llmlint recorded this run: its outcomes were kept, and its rules, diff and conversations were not.
        </p>
      ) : null}
      <section className={cx("llmlint-card", classNames?.result)} aria-label="Result">
        <p className="llmlint-result">
          <span>
            <strong>{failedText(run.counts)}</strong> <OutcomeHint />
          </span>
          {run.rule_set ? (
            <button
              type="button"
              className="llmlint-link"
              onClick={() => {
                ruleSet.current?.scrollIntoView({ block: "start" });
                ruleSet.current?.focus({ preventScroll: true });
              }}
            >
              Rule set: {counted(run.rule_set.rules.length, "rule")} from {counted(sources, "source")} ↓
            </button>
          ) : null}
        </p>
        <OutcomeBar counts={run.counts} />
        {run.errors.length > 0 ? (
          <ul className="llmlint-plain-list" aria-label="What kept judges from answering">
            {run.errors.map((error) => (
              <li key={error}>{error}</li>
            ))}
          </ul>
        ) : null}
      </section>
      <div className="llmlint-run-body">
        <section className={cx("llmlint-card", classNames?.failures)} aria-label="Failures">
          {shown.length > 0 ? (
            <OutcomeList
              run={run.id}
              outcomes={shown}
              ruleSet={run.rule_set}
              conversations={run.conversations}
              marked={marked}
              onPlace={inline ? setPlace : undefined}
              placeHref={fullRunHref}
              hasPlace={hasPlace}
            />
          ) : (
            <p>{run.counts.fail === 0 ? "No rule failed" : "The failures were not recorded"}</p>
          )}
          {cut ? (
            <button type="button" className="llmlint-link" onClick={showEvery}>
              Show {restText(countOutcomes(notable.filter((each) => !shown.includes(each))))}
            </button>
          ) : null}
        </section>
        {inline && (run.diff || diff) ? (
          <section className={cx("llmlint-card", classNames?.diff)} aria-label="Diff">
            {held ? (
              <DiffView diff={held} marks={marks} focus={place} source={run.discovered_by} />
            ) : (
              <Asked asked={asked} what="the diff" />
            )}
          </section>
        ) : null}
      </div>
      <section
        ref={ruleSet}
        tabIndex={-1}
        className={cx("llmlint-card llmlint-run-rules", classNames?.ruleSet)}
        aria-label="Rule set"
      >
        <RunRules run={run} marked={marked} />
      </section>
    </article>
  );
}

/** `the other 7 failed and 1 errored`. */
function restText(counts: Counts): string {
  return `the other ${listed(
    OUTCOMES.filter((outcome) => counts[outcome] > 0).map(
      (outcome) => `${counts[outcome]} ${OUTCOME_TEXT[outcome].toLowerCase()}`,
    ),
  )}`;
}

/** Every place a failure names, as a mark in the diff with the rule and what is wrong there. */
function marksOf(outcomes: readonly RuleOutcome[], names: ReadonlyMap<string, string>): DiffMark[] {
  return outcomes
    .filter((each) => each.outcome === "fail")
    .flatMap(({ rule_id, violations }) =>
      violations.flatMap(({ file, line, end_line, message }) =>
        file === null || line === null
          ? []
          : [
              {
                path: file,
                start: { line, column: null },
                end: { line: Math.max(line, end_line ?? line), column: null },
                tone: "fail" as const,
                title: names.get(rule_id) ?? nameInId(rule_id),
                note: message,
              },
            ],
      ),
    );
}

/** A run's rules, one line for each source with its version and counts, each opening to its rules. */
function RunRules({ run, marked }: { run: HistoryRun; marked: MarkedRules | undefined }): ReactNode {
  const outcomes = new Map(run.outcomes.map((outcome) => [outcome.rule_id, outcome]));
  if (!run.rule_set) {
    return (
      <>
        <p className="llmlint-quiet">Rule set not recorded</p>
        <ul className="llmlint-plain-list" aria-label="Rules">
          {run.outcomes.map((outcome) => (
            <li key={outcome.rule_id} className="llmlint-run-rule">
              <OutcomeWord outcome={outcome.outcome} />
              <OwnLink to={{ view: "rule", rule: outcome.rule_id }} className="llmlint-code-text">
                {nameInId(outcome.rule_id)}
              </OwnLink>
            </li>
          ))}
        </ul>
      </>
    );
  }
  return (
    <>
      <h2 className="llmlint-eyebrow">Rule set</h2>
      {groupBySource(run.rule_set.rules, (rule) => rule).map(({ source, rows }) => (
        <details key={source.id} className="llmlint-run-source">
          <summary>
            <span className="llmlint-run-source-name">
              <strong title={source.id}>{sourceName(source)}</strong>{" "}
              <span className="llmlint-quiet">
                {versionText(source)} · {counted(rows.length, "rule")}
              </span>
            </span>
            <OutcomeCounts
              counts={countOutcomes(
                rows.flatMap((rule) => {
                  const outcome = outcomes.get(rule.id);
                  return outcome ? [outcome] : [];
                }),
              )}
            />
          </summary>
          <ul className="llmlint-plain-list" aria-label={`Rules from ${sourceName(source)}`}>
            {rows.map((rule) => {
              const outcome = outcomes.get(rule.id);
              return (
                <li key={rule.id} className="llmlint-run-rule">
                  {outcome ? (
                    <OutcomeWord outcome={outcome.outcome} />
                  ) : (
                    <span className="llmlint-quiet">Not selected</span>
                  )}
                  <OwnLink to={{ view: "rule", rule: rule.id }} className="llmlint-code-text">
                    {rule.name}
                  </OwnLink>
                  {marked?.rules.includes(rule.id) ? <span className="llmlint-pill">{marked.label}</span> : null}
                  <SourceLink source={rule.source} line={rule.line} url={rule.url} />
                  {/* What needs a person is told in full among the failures. */}
                  {outcome && !NOTABLE.some((each) => each === outcome.outcome) ? (
                    <div className="llmlint-quiet llmlint-run-rule-why">
                      <Reason outcome={outcome} />
                      <Conversations run={run.id} outcome={outcome} conversations={run.conversations} />
                    </div>
                  ) : null}
                </li>
              );
            })}
          </ul>
        </details>
      ))}
    </>
  );
}
