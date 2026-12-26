import type { DiffMark } from "../diff/marks.ts";
import { linesText } from "../diff/marks.ts";
import { formatDay, listed } from "../shared/format.ts";
import { OUTCOME_TEXT } from "../shared/outcomes.tsx";
import type { CaseRun, Expectation, Place, RuleRef, Verdict } from "./types.ts";

/** What a case expects of one rule, and what llmlint said, out of its several expectations. */
export interface RuleExpectations {
  rule: RuleRef;
  /** The verdict expected; `undefined` where the case asks only about relevance. */
  verdict: Verdict | undefined;
  /** Whether the rule is expected to be relevant, where the case says. */
  relevant: boolean | undefined;
  /** Where the case says it. */
  at: Place[];
  /** What the case says of why. */
  rationales: string[];
  /** What llmlint said; `null` when it never judged the case. */
  actual: Expectation["actual"];
  rationale: string | null;
  /** Every place llmlint named. */
  said: Place[];
  /** Whether llmlint's answer was about the expected places; `undefined` where none is expected or
   * nothing was decided. */
  placed: boolean | undefined;
  /** Whether every expectation held. */
  met: boolean;
  /** Why those that did not hold did not. */
  reasons: string[];
}

const keyOf = (rule: RuleRef) => rule.id ?? `#${rule.name}`;

/** A case's expectations gathered by rule, in the order the case has them. */
export function expectationsByRule(expectations: readonly Expectation[]): RuleExpectations[] {
  const rules = new Map<string, Expectation[]>();
  for (const each of expectations) rules.set(keyOf(each.rule), [...(rules.get(keyOf(each.rule)) ?? []), each]);
  return [...rules.values()].flatMap((held) => {
    const [first] = held;
    if (!first) return [];
    const result = held.find((each) => each.kind === "result");
    const relevant = held.find((each) => each.kind === "relevant");
    const places = held.filter((each) => each.kind === "at");
    const decided = places.map((each) => each.met).filter((met) => met !== null);
    const cited = places.flatMap((each) => each.cited);
    return [
      {
        rule: first.rule,
        verdict: result?.expected,
        relevant: relevant?.expected,
        at: places.map((each) => each.expected),
        rationales: held.flatMap((each) => (each.kind === "rationale" ? [each.expected] : [])),
        actual: first.actual,
        rationale: first.rationale,
        said: distinct(cited.length > 0 ? cited : violated(first)),
        placed: decided.length > 0 ? decided.every(Boolean) : undefined,
        met: held.every((each) => each.met === true),
        reasons: held.flatMap((each) => (each.met === false && each.reason ? [each.reason] : [])),
      },
    ];
  });
}

/** Where a violation is, for a case that expects no place and so was given none in full. */
function violated({ violations }: Expectation): Place[] {
  return violations.flatMap(({ file, line, end_line }) =>
    file === null || line === null
      ? []
      : [
          {
            path: file,
            start: { line, column: null },
            end: { line: Math.max(line, end_line ?? line), column: null },
            side: "after" as const,
            text: "",
          },
        ],
  );
}

const placeKey = ({ path, side, start, end }: Place) =>
  JSON.stringify([path, side, start.line, start.column, end.line, end.column]);

function distinct(places: readonly Place[]): Place[] {
  return [...new Map(places.map((place) => [placeKey(place), place])).values()];
}

/** `line 4 and lines 7–9`, each with its file where there are several. */
function placesText(places: readonly Place[]): string {
  const several = new Set(places.map((place) => place.path)).size > 1;
  return listed(
    places.map(
      (place) => `${place.side === "before" ? "removed " : ""}${linesText(place)}${several ? ` of ${place.path}` : ""}`,
    ),
  );
}

/** What a case expected, in the words that keep a fail and a pass apart: `Expected fail, at line 30`,
 * `Expected pass, about line 19`. */
export function expectedText({ verdict, relevant, at }: RuleExpectations): string {
  if (verdict === undefined) {
    return relevant === undefined ? "Expected no verdict" : `Expected ${relevant ? "relevant" : "not relevant"}`;
  }
  if (at.length === 0) return `Expected ${verdict}`;
  return `Expected ${verdict}, ${verdict === "fail" ? "at" : "about"} ${placesText(at)}`;
}

/** What llmlint said, in the same words. A pass names no line: it is about the expected one, or about something else. */
export function saidText({ actual, verdict, at, said, placed }: RuleExpectations): string {
  if (actual === null) return "llmlint did not judge it";
  if (actual === "fail") return said.length > 0 ? `said fail, at ${placesText(said)}` : "said fail, naming no line";
  if (actual === "pass") {
    if (at.length === 0) return "said pass";
    if (verdict === "fail") return "said pass, so it named no line";
    if (placed === undefined) return "said pass";
    return placed ? `said pass, about ${placesText(at)}` : "said pass, about something else";
  }
  return `said ${OUTCOME_TEXT[actual].toLowerCase()}`;
}

/** An earlier run of a case that named a place, for one whose newest named none. */
export interface EarlierRun {
  timestamp: string;
  run: Pick<CaseRun, "expectations">;
}

/** The newest run before the first of `runs` (newest first) in which llmlint named a place, for `rule` where one is given. */
export function earlierNaming(
  runs: readonly (Pick<CaseRun, "expectations"> & { timestamp: string })[],
  rule?: string,
): EarlierRun | undefined {
  const found = runs
    .slice(1)
    .find((run) =>
      expectationsByRule(run.expectations).some(
        (each) => each.said.length > 0 && (rule === undefined || each.rule.id === rule),
      ),
    );
  return found && { timestamp: found.timestamp, run: found };
}

/** Whether a run went wrong and named no place, so that only an earlier one can show where llmlint pointed. */
export function namedNowhere(run: Pick<CaseRun, "passed" | "expectations">): boolean {
  return !run.passed && expectationsByRule(run.expectations).every((each) => each.said.length === 0);
}

/**
 * Where a case says a rule fails or passes and where llmlint pointed, as marks apart from each
 * other. Each is about `rule` alone where one is given; else each names its own.
 */
export function caseMarks(
  run: Pick<CaseRun, "expectations">,
  earlier: EarlierRun | undefined,
  rule?: string,
): DiffMark[] {
  const about = (expectations: readonly Expectation[]) =>
    expectationsByRule(expectations).filter((each) => rule === undefined || each.rule.id === rule);
  const held = about(run.expectations);
  const named = held.length > 1;
  const markOf = (place: Place, rest: Pick<DiffMark, "tone" | "title" | "note">): DiffMark => ({
    path: place.path,
    side: place.side,
    start: place.start,
    end: place.end,
    ...rest,
  });
  const pointed = (each: RuleExpectations, when: string, tone: DiffMark["tone"], from: readonly Expectation[]) =>
    each.said.map((place) =>
      markOf(place, {
        tone,
        title: `llmlint pointed here${named ? ` for ${each.rule.name}` : ""}${when}`,
        note: messageAt(place, each, from) ?? each.rationale,
      }),
    );
  return [
    ...held.flatMap((each) =>
      each.at.map((place) =>
        markOf(place, {
          tone: "accent",
          title: `The case says ${named ? each.rule.name : "the rule"} ${each.verdict === "pass" ? "passes on this" : "fails here"}`,
          note: each.rationales.join(" "),
        }),
      ),
    ),
    ...held.flatMap((each) => pointed(each, "", each.actual === "pass" ? "pass" : "fail", run.expectations)),
    ...(earlier
      ? about(earlier.run.expectations).flatMap((each) =>
          pointed(each, ` on ${formatDay(earlier.timestamp)}, in an earlier run`, "past", earlier.run.expectations),
        )
      : []),
  ];
}

/** The message of the violation that named `place`. */
function messageAt(place: Place, { rule }: RuleExpectations, expectations: readonly Expectation[]): string | undefined {
  const { violations = [] } = expectations.find((each) => keyOf(each.rule) === keyOf(rule)) ?? {};
  const same = violations.find((each) => each.line === place.start.line && each.file === place.path);
  return (same ?? violations.find((each) => each.line === place.start.line))?.message ?? undefined;
}
