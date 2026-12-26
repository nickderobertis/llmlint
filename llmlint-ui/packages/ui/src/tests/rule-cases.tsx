import { type ReactNode, useMemo, useState } from "react";
import type { RuleDefinition } from "../data/types.ts";
import { globMatcher } from "../diff/marks.ts";
import { PatchExcerpt } from "../diff/patch.tsx";
import { counted } from "../shared/format.ts";
import { Glyph } from "../shared/glyph.tsx";
import { ALWAYS, Asked, RepositoryName, When } from "../shared/parts.tsx";
import { type LoadedPages, usePagesUntil } from "../shared/questions.ts";
import { cx, OwnLink, type Styled } from "../shared/ui.tsx";
import { caseMarks, earlierNaming, expectedText, namedNowhere, saidText } from "./expected.ts";
import { LintUnavailable } from "./lint-unavailable.tsx";
import { useRuleCases, useTestCase, useTestDiff, useTestHref } from "./provider.tsx";
import type { RuleCase } from "./rule-cases-data.ts";
import type { TestCase } from "./types.ts";
import { CaseReason } from "./words.tsx";

/** Props of {@link RuleCases}. */
export interface RuleCasesProps extends Styled<"case"> {
  /** The rule's id. */
  rule: string;
  /** The files the rule covers, for a case that names no place. */
  files?: RuleDefinition["files"];
}

/** A rule’s cases, one passing and one failing of them led with and the rest apart. */
function useFeatured(rule: string) {
  const asked = useRuleCases(rule);
  const cases = asked.data?.cases;
  const first = (["pass", "fail"] as const).flatMap(
    (verdict) => cases?.find((each) => each.expected.verdict === verdict) ?? [],
  );
  const led = first.length > 0 ? first : (cases?.slice(0, 1) ?? []);
  const rest = cases?.filter((each) => !led.includes(each)) ?? [];
  return { asked, cases, led, rest };
}

/**
 * One passing and one failing test case of a rule, of each kind the one whose expectation says
 * most, with a link that shows the rest in place. It holds the room of two until they arrive.
 */
export function RuleCases({ rule, files, className, classNames }: RuleCasesProps): ReactNode {
  const { asked, cases, led, rest } = useFeatured(rule);
  const [every, setEvery] = useState(false);
  const [grown, setGrown] = useState(false);
  const covered = useMemo(() => globMatcher(files), [files]);
  if (!cases) {
    return (
      <div className={cx("llmlint-view llmlint-cases", className)}>
        <div className="llmlint-case-room">
          <div className="llmlint-card">
            <Asked asked={asked} what="the test cases" />
          </div>
          <div className="llmlint-card" aria-hidden="true" />
        </div>
        <div className="llmlint-case-more" />
      </div>
    );
  }
  if (cases.length === 0) return <p className="llmlint-quiet">No test case expects anything of this rule</p>;
  const card = (each: RuleCase) => (
    <RuleCaseCard
      key={`${each.row.repository} ${each.row.name}`}
      of={each}
      covered={covered}
      className={classNames?.case}
      onGrow={setGrown}
    />
  );
  return (
    <section className={cx("llmlint-view llmlint-cases", className)} aria-label="Test cases">
      <div className="llmlint-case-room" data-grown={grown ? "" : undefined}>
        {led.map(card)}
      </div>
      {every ? <div className="llmlint-case-rest">{rest.map(card)}</div> : null}
      {/* Its line is held before the cases are here, and where there are no others. */}
      <div className="llmlint-case-more">
        {rest.length === 0 || every ? null : (
          <button type="button" className="llmlint-link" onClick={() => setEvery(true)}>
            Show the other {counted(rest.length, "test case")}
          </button>
        )}
      </div>
    </section>
  );
}

const KIND = { pass: "Passing case", fail: "Failing case" };

function RuleCaseCard({
  of: { row, suite, run, expected },
  covered,
  onGrow,
  className,
}: {
  of: RuleCase;
  covered: (path: string) => boolean;
  onGrow: (grown: boolean) => void;
  className?: string | undefined;
}): ReactNode {
  const hrefFor = useTestHref();
  const ran = run.lint_run !== null;
  const diff = useTestDiff(ran ? { suite, case: row.name } : undefined);
  const { marks, history } = useCaseMarks(row, run, expected.rule.id ?? undefined);
  const patch = diff.data?.document?.patch;
  return (
    <article className={cx("llmlint-card llmlint-case", className)} aria-label={`Test case ${row.name}`}>
      <h3 className="llmlint-eyebrow">{expected.verdict ? KIND[expected.verdict] : "Case about relevance"}</h3>
      <p>
        <OwnLink
          to={hrefFor({ view: "case", repository: row.repository, name: row.name })}
          className="llmlint-code-text"
        >
          {row.name}
        </OwnLink>{" "}
        <span className="llmlint-quiet">
          <RepositoryName repository={row.repository} />
        </span>
      </p>
      {history.error ? <CaseHistoryAsked asked={history} what="this case’s earlier runs" /> : null}
      {patch ? (
        <PatchExcerpt patch={patch} marks={marks} covered={covered} onOpen={onGrow} />
      ) : (
        <>
          <PlaceTexts places={expected.at} />
          {diff.data ? (
            <LintUnavailable answer={diff.data} what="diff" />
          ) : ran ? (
            <Asked asked={diff} what="the diff" />
          ) : null}
        </>
      )}
      {/* A place in the diff already carries the reason in its note. */}
      {(patch && expected.at.length > 0 ? [] : expected.rationales).map((rationale) => (
        <p key={rationale}>{rationale}</p>
      ))}
      <p className="llmlint-case-words">
        <Glyph shape={run.passed ? (expected.verdict ?? "pass") : "errored"} />
        <span>
          {expectedText(expected)}; {saidText(expected)}{" "}
          <span className="llmlint-quiet">
            · <When at={row.last_run} />
          </span>
        </span>
      </p>
      <CaseReason run={run} />
    </article>
  );
}

/** The words that stand at each place a case names, for where its diff cannot be shown. */
export function PlaceTexts({ places }: { places: readonly { path: string; text: string }[] }): ReactNode {
  return places
    .filter((place) => place.text)
    .map((place) => (
      <figure key={`${place.path} ${place.text}`} className="llmlint-place-text">
        <figcaption className="llmlint-quiet llmlint-code-text">{place.path}</figcaption>
        <pre>{place.text}</pre>
      </figure>
    ));
}

/** What stands for the part of a case's history that is not here, whichever of its pages were read. */
export function CaseHistoryAsked({ asked, what }: { asked: LoadedPages<TestCase>; what: string }): ReactNode {
  return <Asked asked={{ data: undefined, error: asked.error, retry: asked.retry }} what={what} />;
}

/** A case's marks, an earlier run's among them where only that one named a place, and the history that one is read from. */
export function useCaseMarks(
  { name, repository }: { name: string; repository: string | null },
  run: RuleCase["run"],
  rule?: string,
) {
  const wanted = namedNowhere(run);
  const history = useTestCase(
    wanted ? { name, since: ALWAYS, ...(repository === null ? {} : { repository }) } : undefined,
  );
  const runs = history.pages.flatMap((page) => page.runs);
  const earlier = wanted ? earlierNaming(runs, rule) : undefined;
  usePagesUntil(earlier !== undefined, history);
  // biome-ignore lint/correctness/useExhaustiveDependencies: an earlier run is told apart by when it was
  const marks = useMemo(() => caseMarks(run, earlier, rule), [run, earlier?.timestamp, rule]);
  return { marks, history };
}
