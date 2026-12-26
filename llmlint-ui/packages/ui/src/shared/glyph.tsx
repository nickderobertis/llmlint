import type { ReactNode } from "react";

/** The shapes a result is told apart by, beside its word and its colour. */
export type Shape = "fail" | "pass" | "errored" | "ignored" | "skipped" | "not_relevant" | "accent" | "past";

/** Each shape within a box 10 wide and 22 high. */
export const SHAPES: Record<Shape, ReactNode> = {
  fail: <rect x="1" y="1" width="8" height="20" rx="2" />,
  pass: <rect x="1" y="7" width="8" height="8" rx="2" />,
  errored: <path d="M5 5l5 11h-10z" />,
  ignored: <path d="M5 6l5 5-5 5-5-5z" />,
  skipped: <path d="M1 10h8v2h-8z" />,
  not_relevant: <circle cx="5" cy="11" r="3.2" fill="none" stroke="currentColor" strokeWidth="1.5" />,
  accent: <rect x="1" y="6" width="8" height="10" fill="none" stroke="currentColor" strokeWidth="2" />,
  past: (
    <rect x="1" y="6" width="8" height="10" fill="none" stroke="currentColor" strokeWidth="2" strokeDasharray="2 2" />
  ),
};

/** A result's shape, drawn beside its word and so hidden from a screen reader. */
export function Glyph({ shape }: { shape: Shape }): ReactNode {
  return (
    <svg
      className="llmlint-glyph"
      data-shape={shape}
      viewBox="0 0 10 22"
      width="10"
      height="22"
      fill="currentColor"
      aria-hidden="true"
    >
      {SHAPES[shape]}
    </svg>
  );
}
