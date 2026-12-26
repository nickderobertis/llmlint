import type { ReactNode } from "react";
import type { Outcome } from "../data/types.ts";
import { counted, formatDay, formatFull, formatNumber } from "../shared/format.ts";
import { SHAPES } from "../shared/glyph.tsx";
import { useWidth } from "../shared/measure.ts";
import { countOutcomes, OUTCOME_TEXT, OUTCOMES } from "../shared/outcomes.tsx";
import { cx, type Styled } from "../shared/ui.tsx";

/** One mark of a strip. */
export interface StripMark {
  outcome: Outcome;
  timestamp: string;
}

const STEP = 12.6;
const NARROW_STEP = 11.5;
const NARROW = 600;
/** Drawn before the width is known, and on a server. */
const UNMEASURED = 31;

/** Outcomes as shapes on one line, the oldest first, named to a screen reader by how many there are. */
export function Strip({ marks, label, step = 11 }: { marks: readonly StripMark[]; label: string; step?: number }) {
  const counts = countOutcomes(marks);
  const summary = OUTCOMES.filter((outcome) => counts[outcome] > 0)
    .map((outcome) => `${counts[outcome]} ${OUTCOME_TEXT[outcome].toLowerCase()}`)
    .join(", ");
  const width = marks.length * step;
  return (
    <svg
      className="llmlint-strip-marks"
      role="img"
      aria-label={`${label}${summary && `: ${summary}`}`}
      viewBox={`0 0 ${width} 22`}
      width={width}
      height={22}
    >
      {marks.map((mark, index) => (
        <g
          // biome-ignore lint/suspicious/noArrayIndexKey: two marks may share a moment, and a mark has no state
          key={index}
          transform={`translate(${index * step} 0)`}
          data-outcome={mark.outcome}
          fill="currentColor"
        >
          <title>{`${OUTCOME_TEXT[mark.outcome]}, ${formatFull(mark.timestamp)}`}</title>
          {SHAPES[mark.outcome]}
        </g>
      ))}
    </svg>
  );
}

/** Props of {@link OutcomeStrip}. */
export interface OutcomeStripProps extends Styled<"marks" | "caption"> {
  /** Evaluations, newest first, as a rule's history gives them. */
  evaluations: readonly StripMark[];
  /** How many there are in all; as many as `evaluations` holds when absent. */
  total?: number;
}

/** As many of the newest evaluations as the width holds, oldest first, and the words for how many that is. */
function useFitting(evaluations: readonly StripMark[], total: number | undefined) {
  const [root, width] = useWidth<HTMLDivElement>();
  const all = Math.max(total ?? 0, evaluations.length);
  const step = width === undefined || width < NARROW ? NARROW_STEP : STEP;
  const room = width === undefined ? UNMEASURED : Math.max(1, Math.floor(width / step));
  const shown = evaluations.slice(0, room).reverse();
  const caption =
    shown.length < all
      ? `Latest ${formatNumber(shown.length)} of ${formatNumber(all)}`
      : all === 1
        ? "1 evaluation"
        : `All ${counted(all, "evaluation")}`;
  return { root, shown, step, caption };
}

/** The newest evaluations that fit on one line, oldest first, and how many of all that is. */
export function OutcomeStrip({ evaluations, total, className, classNames }: OutcomeStripProps): ReactNode {
  const { root, shown, step, caption } = useFitting(evaluations, total);
  const [oldest, newest] = [shown[0], shown.at(-1)];
  return (
    <div ref={root} className={cx("llmlint-strip", className)}>
      {oldest && newest ? (
        <>
          <div className={classNames?.marks}>
            <Strip marks={shown} label={caption} step={step} />
          </div>
          <p className={cx("llmlint-quiet llmlint-strip-caption", classNames?.caption)} suppressHydrationWarning>
            <span>{caption}</span>
            <span>
              {formatDay(oldest.timestamp) === formatDay(newest.timestamp)
                ? formatDay(newest.timestamp)
                : `${formatDay(oldest.timestamp)} to ${formatDay(newest.timestamp)}`}
            </span>
          </p>
        </>
      ) : (
        <p className="llmlint-quiet">No evaluations in these dates</p>
      )}
    </div>
  );
}
