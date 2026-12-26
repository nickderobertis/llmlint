import type { ReactNode } from "react";
import { counted, formatFull, formatMoment, formatNumber, NOT_RECORDED, repositoryName } from "./format.ts";
import { Hint } from "./hint.tsx";
import type { Loaded, LoadedPages } from "./questions.ts";
import { cx } from "./ui.tsx";

/** A moment in words, with the whole of it for whoever wants it. */
export function When({ at }: { at: string | null }): ReactNode {
  if (at === null) return <span className="llmlint-quiet">{NOT_RECORDED}</span>;
  return (
    // Its words depend on the reader's clock and zone, which a server drawing it does not know.
    <time dateTime={at} title={formatFull(at)} suppressHydrationWarning>
      {formatMoment(at)}
    </time>
  );
}

/** A repository's name, its host in the tooltip. */
export function RepositoryName({ repository }: { repository: string | null }): ReactNode {
  return (
    <span className={cx("llmlint-repository", repository === null && "llmlint-quiet")} title={repository ?? undefined}>
      {repositoryName(repository)}
    </span>
  );
}

/** What stands while a question is asked and where it could not be answered. */
export function Asked({ asked, what }: { asked: Pick<Loaded<unknown>, "data" | "error" | "retry">; what: string }) {
  if (asked.error) {
    return (
      <div className="llmlint-error" role="alert">
        <p>
          {asked.data ? `Could not read ${what} again: ` : `Could not read ${what}: `}
          {asked.error.message}
        </p>
        <button type="button" className="llmlint-button" onClick={asked.retry}>
          Try again
        </button>
      </div>
    );
  }
  if (asked.data) return null;
  return (
    <p className="llmlint-quiet" role="status">
      Reading {what}…
    </p>
  );
}

/**
 * What `children` draw of an answer, with why it could not be read again above it where that failed:
 * older data never stands as if it were new. A document `given` by the consumer stands in for the question.
 */
export function Answered<T>({
  given,
  asked,
  what,
  children,
}: {
  given?: T | undefined;
  asked: Pick<Loaded<T>, "data" | "error" | "retry">;
  what: string;
  children: (answer: T) => ReactNode;
}): ReactNode {
  if (given !== undefined) return children(given);
  return (
    <>
      <Asked asked={asked} what={what} />
      {asked.data === undefined ? null : children(asked.data)}
    </>
  );
}

/** How much of a list is shown, and the way to the rest. */
export function More({
  shown,
  total,
  noun,
  plural,
  list,
}: {
  shown: number;
  total: number;
  noun: string;
  plural?: string;
  list: Pick<LoadedPages<unknown>, "hasMore" | "more" | "loading"> | undefined;
}): ReactNode {
  if (!list?.hasMore) return null;
  return (
    <p className="llmlint-more">
      <span className="llmlint-quiet">
        {formatNumber(shown)} of {counted(total, noun, plural)} shown
      </span>{" "}
      <button type="button" className="llmlint-link" onClick={list.more} disabled={list.loading}>
        {list.loading ? "Reading more…" : "Show more"}
      </button>
    </p>
  );
}

/** A choice of one of several, named to a screen reader by `label`. */
export function Choice<Value extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: Value;
  options: readonly { value: Value; text: string }[];
  onChange: (value: Value) => void;
}): ReactNode {
  return (
    <select
      className="llmlint-choice"
      aria-label={label}
      value={value}
      onChange={(event) => {
        const chosen = options.find((option) => option.value === event.target.value);
        if (chosen) onChange(chosen.value);
      }}
    >
      {options.map((option) => (
        <option key={option.value} value={option.value}>
          {option.text}
        </option>
      ))}
    </select>
  );
}

/** The repositories a list can be narrowed to, the one it is narrowed to always among them, and why
 * some may be missing where `asked`, the question that names them, could not be answered. */
export function RepositoryChoice({
  repositories,
  asked,
  value,
  onChange,
}: {
  repositories: readonly (string | null)[];
  asked?: Pick<Loaded<unknown>, "data" | "error" | "retry">;
  value: string;
  onChange: (repository: string) => void;
}): ReactNode {
  const named = [...new Set([...repositories, value])].filter((each): each is string => Boolean(each));
  return (
    <>
      {named.length < 2 && !value ? null : (
        <Choice
          label="Repository"
          value={value}
          options={[
            { value: "", text: "Every repository" },
            ...named
              .map((repository) => ({ value: repository, text: repositoryName(repository) }))
              .sort((a, b) => a.text.localeCompare(b.text)),
          ]}
          onChange={onChange}
        />
      )}
      {asked?.error ? <Asked asked={asked} what="the repositories to narrow by" /> : null}
    </>
  );
}

/** How many days back a question looks: a number of them, or every date. */
export type Dates = "7" | "30" | "90" | "365" | "all";

const DAY = 24 * 60 * 60 * 1000;

/** Before any run there is. */
export const ALWAYS = "1970-01-01T00:00:00Z";

/** The first moment `dates` cover. The last 90 days are what a question covers without one. */
export function sinceOf(dates: Dates, now = Date.now()): string | undefined {
  if (dates === "90") return undefined;
  if (dates === "all") return ALWAYS;
  return `${new Date(now - Number(dates) * DAY).toISOString().slice(0, 19)}Z`;
}

/** Which dates are shown. */
export function DatesChoice({ value, onChange }: { value: Dates; onChange: (dates: Dates) => void }): ReactNode {
  return (
    <Choice
      label="Dates"
      value={value}
      options={[
        { value: "7", text: "Last 7 days" },
        { value: "30", text: "Last 30 days" },
        { value: "90", text: "Last 90 days" },
        { value: "365", text: "Last year" },
        { value: "all", text: "All dates" },
      ]}
      onChange={onChange}
    />
  );
}

/** A judge's conversation that was not kept, and what would have kept it. */
export function ConversationNotRecorded(): ReactNode {
  return (
    <span className="llmlint-quiet">
      Conversation not recorded{" "}
      <Hint label="How to record conversations">
        oneharness records conversations while its <code>history</code> setting is on: set <code>history = true</code>{" "}
        in its config, or <code>ONEHARNESS_HISTORY=1</code>.
      </Hint>
    </span>
  );
}
