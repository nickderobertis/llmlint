import type { ReactNode } from "react";
import type { Counts } from "../data/types.ts";
import { OUTCOME_TEXT, OUTCOMES, OutcomeCounts } from "../shared/outcomes.tsx";
import { cx, type Styled } from "../shared/ui.tsx";

/** Props of {@link OutcomeBar}. */
export interface OutcomeBarProps extends Styled<"bar" | "counts"> {
  counts: Counts;
}

/** How a run came out, as a bar and as counts of all six outcomes, failures first. */
export function OutcomeBar({ counts, className, classNames }: OutcomeBarProps): ReactNode {
  const present = OUTCOMES.filter((outcome) => counts[outcome] > 0);
  return (
    <div className={cx("llmlint-outcome-bar", className)}>
      {/* The counts under it say the same in words. */}
      <svg className={cx("llmlint-bar", classNames?.bar)} aria-hidden="true" width="100%" height="22">
        <Segments counts={counts} present={present} />
      </svg>
      <OutcomeCounts counts={counts} all className={classNames?.counts ?? ""} />
    </div>
  );
}

function Segments({ counts, present }: { counts: Counts; present: readonly (keyof Counts)[] }): ReactNode {
  const total = present.reduce((sum, outcome) => sum + counts[outcome], 0);
  let before = 0;
  return present.map((outcome) => {
    const start = (before / total) * 100;
    before += counts[outcome];
    return (
      <rect
        key={outcome}
        data-outcome={outcome}
        data-count={counts[outcome]}
        fill="currentColor"
        x={`${start}%`}
        width={`${(counts[outcome] / total) * 100}%`}
        height="22"
      >
        <title>{`${counts[outcome]} ${OUTCOME_TEXT[outcome]}`}</title>
      </rect>
    );
  });
}
