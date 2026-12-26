import type { ReactNode } from "react";
import { formatMoment, listed } from "./format.ts";
import { Glyph } from "./glyph.tsx";
import { Choice } from "./parts.tsx";

/** What a document says of one source its history came through. */
export interface DiscoveryState {
  name: string;
  state: "ok" | "unavailable";
  reason: string | null;
  retry_after_seconds: number | null;
  missing_env: readonly string[];
  last_reached: string | null;
  more: boolean;
}

/** This machine's own history, as documents name it. */
const LOCAL = "local";

/** The sources beside this machine's own history. With none, nothing is said of sources. */
export function otherSources(discovery: readonly DiscoveryState[] | undefined): readonly DiscoveryState[] {
  return discovery?.filter((source) => source.name !== LOCAL) ?? [];
}

/** A source as a person reads it. */
export const sourceText = (name: string) => (name === LOCAL ? "This machine" : name);

/** Why a source is unavailable, in plain words. */
function whyText({ reason, missing_env, retry_after_seconds }: DiscoveryState): string {
  const unset =
    missing_env.length > 0
      ? `the variable${missing_env.length > 1 ? "s" : ""} ${listed(missing_env)} ${missing_env.length > 1 ? "are" : "is"} not set`
      : undefined;
  const words: Record<string, string> = {
    "not-yet-reached": "it has not been asked yet",
    "not-started": "its program could not be started",
    crashed: "its program stopped before it answered",
    "timed-out": "it timed out",
    "invalid-answer": "its answer could not be read",
    "unsupported-version": "it answers in a version that cannot be read here",
    config: unset ?? "it is not set up correctly",
    auth: `it is not signed in${unset ? `, and ${unset}` : ""}`,
    "rate-limited": "it is rate limited",
    unavailable: "the service behind it cannot be reached",
  };
  const why = words[reason ?? ""] ?? "it gave no reason";
  if (retry_after_seconds === null) return why;
  const minutes = Math.ceil(retry_after_seconds / 60);
  return `${why}, and asks to be left alone for ${minutes} min`;
}

/**
 * The sources a list may be missing something from, above it: why each is unavailable and when it
 * was last reached, and which have more to fetch. `of` is what they hold, such as "llmlint’s runs".
 */
export function SourceNotices({
  discovery,
  of,
}: {
  discovery: readonly DiscoveryState[] | undefined;
  of: string;
}): ReactNode {
  const notable = otherSources(discovery).filter((source) => source.state === "unavailable" || source.more);
  if (notable.length === 0) return null;
  return (
    <ul className="llmlint-notices" aria-label={`Sources of ${of}`}>
      {notable.map((source) => (
        <li key={source.name}>
          <Glyph shape={source.state === "unavailable" ? "errored" : "not_relevant"} />
          <span>
            {source.state === "unavailable" ? (
              <>
                <strong>{source.name}</strong>, a source of {of}, is unavailable: {whyText(source)}.{" "}
                <span suppressHydrationWarning>
                  {source.last_reached === null
                    ? "It was never reached."
                    : `It was last reached ${formatMoment(source.last_reached)}.`}
                </span>{" "}
              </>
            ) : null}
            {source.more ? (
              <>
                {source.state === "ok" ? <strong>{source.name}</strong> : "It"} has more of {of} to fetch.
              </>
            ) : null}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** The sources a list can be narrowed to, offered only where there is more than one. */
export function SourceChoice({
  discovery,
  value,
  onChange,
}: {
  discovery: readonly DiscoveryState[] | undefined;
  value: string;
  onChange: (source: string) => void;
}): ReactNode {
  const others = otherSources(discovery);
  if (others.length === 0) return null;
  return (
    <Choice
      label="Source"
      value={value}
      options={[
        { value: "", text: "Every source" },
        { value: LOCAL, text: sourceText(LOCAL) },
        ...others.map(({ name }) => ({ value: name, text: name })),
      ]}
      onChange={onChange}
    />
  );
}

/** The source a run came through, named only where there is more than one. */
export function CameThrough({
  discovery,
  name,
}: {
  discovery: readonly DiscoveryState[] | undefined;
  name: string;
}): ReactNode {
  if (otherSources(discovery).length === 0) return null;
  return <span className="llmlint-quiet llmlint-came-through">{sourceText(name)}</span>;
}
