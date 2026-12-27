import type { Counts, Outcome } from "@llmlint/sdk/types";
import type { ReactNode } from "react";
import { formatNumber } from "./format.ts";
import { Glyph } from "./glyph.tsx";
import { Hint } from "./hint.tsx";
import { cx } from "./ui.tsx";

const READ_ORDER = [
  "fail",
  "errored",
  "ignored",
  "skipped",
  "not_relevant",
  "pass",
] as const satisfies readonly Outcome[];

/**
 * Every outcome in the order a run is read: what needs a person first. One the SDK gains does not
 * compile until it has its place in that order.
 */
export const OUTCOMES: Exclude<Outcome, (typeof READ_ORDER)[number]> extends never ? readonly Outcome[] : never =
  READ_ORDER;

/** Each outcome's word. */
export const OUTCOME_TEXT: Record<Outcome, string> = {
  fail: "Failed",
  errored: "Errored",
  ignored: "Ignored",
  skipped: "Skipped",
  not_relevant: "Not relevant",
  pass: "Passed",
};

const OUTCOME_MEANING: Record<Outcome, string> = {
  fail: "The judge found that the rule does not hold.",
  errored: "No judge gave an answer that could be read.",
  ignored: "The rule failed, and a comment in the code says to ignore it there.",
  skipped: "No judge was asked, since the change holds no file the rule covers.",
  not_relevant: "The judge found that the rule does not apply to this change.",
  pass: "The judge found that the rule holds.",
};

/** An outcome as its shape and its word. */
export function OutcomeWord({ outcome, className }: { outcome: Outcome; className?: string }): ReactNode {
  return (
    <span className={cx("llmlint-outcome", className)} data-outcome={outcome}>
      <Glyph shape={outcome} />
      {OUTCOME_TEXT[outcome]}
    </span>
  );
}

/** How many of each outcome there are, those there are none of left out unless `all`. */
export function OutcomeCounts({
  counts,
  all = false,
  className,
}: {
  counts: Counts;
  all?: boolean;
  className?: string;
}): ReactNode {
  return (
    <ul className={cx("llmlint-counts", className)} aria-label="Outcomes">
      {OUTCOMES.filter((outcome) => all || counts[outcome] > 0).map((outcome) => (
        <li key={outcome} data-outcome={outcome} className="llmlint-outcome">
          <Glyph shape={outcome} />
          <b>{formatNumber(counts[outcome])}</b> {OUTCOME_TEXT[outcome]}
        </li>
      ))}
    </ul>
  );
}

/** What the outcomes mean and which of them "failed" is out of, kept off the page until wanted. */
export function OutcomeHint(): ReactNode {
  return (
    <Hint label="What the outcomes mean">
      {OUTCOMES.map((outcome) => (
        <span key={outcome} className="llmlint-hint-line">
          <strong>{OUTCOME_TEXT[outcome]}</strong>: {OUTCOME_MEANING[outcome]}
        </span>
      ))}
      <span className="llmlint-hint-line">“2 of 8 failed” counts those that passed or failed alone.</span>
    </Hint>
  );
}

/** Every evaluation, whatever came of it. */
export function totalOf(counts: Counts): number {
  return OUTCOMES.reduce((sum, outcome) => sum + counts[outcome], 0);
}

/** `2 of 8 failed`, out of those a judge found to hold or not. */
export function failedText(counts: Counts): string {
  const judged = counts.pass + counts.fail;
  return judged === 0 ? "None passed or failed" : `${formatNumber(counts.fail)} of ${formatNumber(judged)} failed`;
}

/** How many of each outcome `rows` hold. */
export function countOutcomes(rows: readonly { outcome: Outcome }[]): Counts {
  const counts: Counts = { pass: 0, fail: 0, not_relevant: 0, skipped: 0, ignored: 0, errored: 0 };
  for (const { outcome } of rows) counts[outcome] += 1;
  return counts;
}
