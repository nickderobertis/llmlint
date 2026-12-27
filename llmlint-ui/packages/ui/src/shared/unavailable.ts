import type { Unavailable } from "@llmlint/sdk/types";
import { sourceText } from "./discovery.tsx";

const WHY: Record<Exclude<Unavailable, "unreachable">, (what: string) => string> = {
  "not-recorded": (what) => `The ${what} was not kept.`,
  missing: (what) => `The ${what} is gone: its record was removed.`,
  unreadable: (what) => `The ${what} cannot be read: its record is damaged.`,
};

/** Why a part of a run cannot be shown, in plain words, naming the source that holds it. */
export function unavailableText(reason: Unavailable, what: string, source: string | undefined): string {
  if (reason !== "unreachable") return WHY[reason](what);
  const holder = source && source !== "local" ? `the source ${sourceText(source)}, which` : "a source that";
  return `The ${what} is held by ${holder} cannot be reached now.`;
}
