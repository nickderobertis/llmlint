import type { Discovery, HistoryConversation, HistoryDiff, HistoryRun, RuleDefinition } from "@llmlint/sdk/types";
import type { RuleEvaluation, TestSuite, Wording } from "@llmlint/test-sdk/types";

/** Whether the made-up server's links have been made: `pending` ones are after so many asks. */
export type LinkMaking = "ready" | "unavailable" | { pendingFor: number };

/** The lint run behind one case of one suite run. */
export interface CaseLint {
  run?: HistoryRun;
  diff?: HistoryDiff;
  conversations?: HistoryConversation[];
  /** Why none of them can be given. */
  unavailable?: "no-lint-run" | "missing" | "older-llmlint" | "unreachable";
  needs?: string;
}

/** A whole made-up history, from which every answer is computed. */
export interface FixtureHistory {
  /** What time it is there: with no dates asked, answers cover the 90 days before. */
  now: string;
  runs: HistoryRun[];
  /** Diffs by run; a run with a diff and none here kept no text. */
  diffs: Record<string, HistoryDiff>;
  /** Conversations by run, in the run's order. */
  conversations: Record<string, HistoryConversation[]>;
  /** Rules declared that no run has judged. */
  declared: { definition: RuleDefinition; repositories: string[] }[];
  discovery: Discovery[];
  links: LinkMaking;
  /** llmlint-test's own history, wholly apart; `undefined` where it is not installed. */
  tests: FixtureTests | undefined;
}

/** llmlint-test's part of a made-up history. */
export interface FixtureTests {
  state: "available" | "unreadable";
  version: string;
  needs: string | null;
  suites: TestSuite[];
  evaluations: RuleEvaluation[];
  wordings: Wording[];
  /** Lint runs, by `caseKey`. */
  lint: Record<string, CaseLint>;
  discovery: Discovery[];
}

export const caseKey = (suite: string, name: string) => `${suite}\n${name}`;

/** Names one source of history; an unavailable one with the facts given. */
export function source(name: string, facts: Partial<Discovery> = {}): Discovery {
  return {
    name,
    state: "ok",
    reason: null,
    retry_after_seconds: null,
    missing_env: [],
    last_reached: "2026-07-06T12:00:00Z",
    more: false,
    ...facts,
  };
}
