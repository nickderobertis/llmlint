import { sourceText } from "./discovery.tsx";

/** Why a part of a run cannot be shown, in plain words, naming the source that holds it. */
export function unavailableText(reason: string, what: string, source: string | undefined): string {
  switch (reason) {
    case "not-recorded":
      return `The ${what} was not kept.`;
    case "missing":
      return `The ${what} is gone: its record was removed.`;
    case "unreadable":
      return `The ${what} cannot be read: its record is damaged.`;
    case "unreachable":
      return source && source !== "local"
        ? `The ${what} is held by the source ${sourceText(source)}, which cannot be reached now.`
        : `The ${what} is held by a source that cannot be reached now.`;
    default:
      return `The ${what} is not available.`;
  }
}
