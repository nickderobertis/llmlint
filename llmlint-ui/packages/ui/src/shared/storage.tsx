import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { sourceText } from "./discovery.tsx";
import { counted, formatBytes, formatDay, formatNumber, repositoryName } from "./format.ts";
import { Choice, RepositoryName } from "./parts.tsx";
import { type Column, Table } from "./table.tsx";
import { cx, type Styled } from "./ui.tsx";

/** The parts of a storage view a consumer can class. */
export type StoragePart = "heading" | "repositories" | "dialog";

/** What one tool's history takes on this machine. */
export interface StorageFacts {
  bytes: number;
  /** How many runs that is. */
  runs: number;
  /** The part of `bytes` that is of one kind, in words, such as "1.5 KB of it diffs". */
  part: string;
  oldest: string | null;
  repositories: readonly { repository: string | null; runs: number; bytes: number }[];
  /** What is indexed of other sources, which is only read. */
  discovered: readonly { name: string; bytes: number }[];
}

/** Which runs to remove; without `apply` they are only counted. */
export interface RemovalQuery {
  before: string;
  repository?: string;
  apply: boolean;
}

/** One tool's history on disk, by repository, with its own removal. */
export function StoragePanel({
  tool,
  noun,
  loses,
  facts,
  remove,
  onRemoved,
  className,
  classNames,
}: Styled<StoragePart> & {
  /** Whose history it is. */
  tool: string;
  /** What it calls a run, such as "run". */
  noun: string;
  /** What a removal cannot bring back. */
  loses: string;
  facts: StorageFacts;
  /** Removes runs, or counts them; absent where nothing can be removed. */
  remove?: ((query: RemovalQuery) => Promise<{ runs: number; bytes: number }>) | undefined;
  onRemoved: () => void;
}): ReactNode {
  const [asking, setAsking] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const asked = useRef(false);
  // The page takes focus only once the dialog over it is gone.
  useEffect(() => {
    if (asked.current && !asking) opener.current?.focus();
    asked.current = asking;
  }, [asking]);
  const most = Math.max(1, ...facts.repositories.map((each) => each.bytes));
  const plural = `${noun}s`;
  const columns: Column<StorageFacts["repositories"][number]>[] = [
    { key: "repository", title: "Repository", cell: (row) => <RepositoryName repository={row.repository} /> },
    { key: "runs", title: `${plural[0]?.toUpperCase()}${plural.slice(1)}`, cell: (row) => formatNumber(row.runs) },
    {
      key: "space",
      title: "Space",
      cell: (row) => (
        <>
          <svg className="llmlint-space" width="100%" height="14" aria-hidden="true">
            <rect width={`${(row.bytes / most) * 100}%`} height="14" rx="3" fill="currentColor" />
          </svg>
          <span className="llmlint-nowrap">{formatBytes(row.bytes)}</span>
        </>
      ),
    },
  ];
  return (
    <section className={cx("llmlint-view llmlint-storage llmlint-card", className)} aria-label={`${tool} storage`}>
      <div className={cx("llmlint-storage-heading", classNames?.heading)}>
        <h2>{tool}</h2>
        {remove && facts.runs > 0 ? (
          <button ref={opener} type="button" className="llmlint-button" onClick={() => setAsking(true)}>
            Remove old {plural}
          </button>
        ) : null}
      </div>
      <p>
        {formatBytes(facts.bytes)} in {counted(facts.runs, noun)}
        <span className="llmlint-quiet" suppressHydrationWarning>
          {facts.oldest ? ` · since ${formatDay(facts.oldest)}` : ""}
          {facts.bytes > 0 ? ` · ${facts.part}` : ""}
        </span>
      </p>
      {facts.repositories.length > 0 ? (
        <div className={classNames?.repositories}>
          <Table
            name="storage"
            label={`${tool} by repository`}
            columns={columns}
            rows={facts.repositories}
            rowKey={(row) => row.repository ?? ""}
          />
        </div>
      ) : null}
      {facts.discovered.length > 0 ? (
        <div>
          <h3 className="llmlint-eyebrow">Other sources</h3>
          <p className="llmlint-quiet">
            What is kept here to list their {plural}. They are only read, so nothing of theirs can be removed.
          </p>
          <ul className="llmlint-plain-list" aria-label={`Other sources of ${tool}`}>
            {facts.discovered.map((source) => (
              <li key={source.name}>
                {sourceText(source.name)} <span className="llmlint-quiet">{formatBytes(source.bytes)}</span>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {asking && remove ? (
        <RemovalDialog
          tool={tool}
          noun={noun}
          loses={loses}
          facts={facts}
          remove={remove}
          className={classNames?.dialog}
          onClose={(removed) => {
            setAsking(false);
            if (removed) onRemoved();
          }}
        />
      ) : null}
    </section>
  );
}

const DAY = 24 * 60 * 60 * 1000;
const AGES = [
  { value: "30", text: "30 days" },
  { value: "90", text: "90 days" },
  { value: "180", text: "180 days" },
  { value: "365", text: "a year" },
] as const;
type Age = (typeof AGES)[number]["value"];

const beforeOf = (age: Age) => `${new Date(Date.now() - Number(age) * DAY).toISOString().slice(0, 19)}Z`;

/** Says what a removal would take, and removes it only when told to. */
function RemovalDialog({
  tool,
  noun,
  loses,
  facts,
  remove,
  onClose,
  className,
}: {
  tool: string;
  noun: string;
  loses: string;
  facts: StorageFacts;
  remove: (query: RemovalQuery) => Promise<{ runs: number; bytes: number }>;
  onClose: (removed: boolean) => void;
  className?: string | undefined;
}): ReactNode {
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useId();
  // One object, so what is removed is exactly what was counted.
  const [choice, setChoice] = useState(() => ({ age: "30" as Age, before: beforeOf("30"), repository: "" }));
  const [found, setFound] = useState<{ choice: typeof choice; runs: number; bytes: number }>();
  const [error, setError] = useState<string>();
  const [removing, setRemoving] = useState(false);
  const asking = useRef(remove);
  asking.current = remove;
  const queryOf = (of: typeof choice, apply: boolean): RemovalQuery => ({
    before: of.before,
    ...(of.repository ? { repository: of.repository } : {}),
    apply,
  });
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
  }, []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: only a new choice is counted anew
  useEffect(() => {
    let current = true;
    setError(undefined);
    asking.current(queryOf(choice, false)).then(
      ({ runs, bytes }) => current && setFound({ choice, runs, bytes }),
      (failed: unknown) => current && setError(failed instanceof Error ? failed.message : String(failed)),
    );
    return () => {
      current = false;
    };
  }, [choice]);
  const counts = found?.choice === choice ? found : undefined;
  const apply = async () => {
    setRemoving(true);
    try {
      await remove(queryOf(choice, true));
      onClose(true);
    } catch (failed) {
      setError(failed instanceof Error ? failed.message : String(failed));
      setRemoving(false);
    }
  };
  const repositories = facts.repositories.flatMap(({ repository }) => (repository === null ? [] : [repository]));
  return (
    <dialog
      ref={dialog}
      className={cx("llmlint-dialog", className)}
      aria-labelledby={heading}
      onCancel={(event) => {
        event.preventDefault();
        if (!removing) onClose(false);
      }}
    >
      <h2 id={heading}>
        {counts ? `Remove ${formatNumber(counts.runs)} of ${tool}’s ${noun}s?` : `Remove ${tool}’s old ${noun}s?`}
      </h2>
      <div className="llmlint-controls">
        {tool}’s {noun}s older than{" "}
        <Choice
          label="Older than"
          value={choice.age}
          options={AGES}
          onChange={(age) => setChoice({ ...choice, age, before: beforeOf(age) })}
        />{" "}
        in{" "}
        <Choice
          label="In"
          value={choice.repository}
          options={[
            { value: "", text: "every repository" },
            ...repositories.map((repository) => ({ value: repository, text: repositoryName(repository) })),
          ]}
          onChange={(repository) => setChoice({ ...choice, repository })}
        />
      </div>
      <p role="status">
        {counts
          ? `This frees ${formatBytes(counts.bytes)}. ${formatNumber(facts.runs - counts.runs)} of ${tool}’s ${noun}s stay.`
          : error
            ? ""
            : "Counting…"}
      </p>
      <p className="llmlint-quiet">{loses}</p>
      {error ? (
        <p className="llmlint-error" role="alert">
          {error}
        </p>
      ) : null}
      <div className="llmlint-dialog-buttons">
        <button type="button" className="llmlint-button" disabled={removing} onClick={() => onClose(false)}>
          Cancel
        </button>
        <button
          type="button"
          className="llmlint-button llmlint-button-remove"
          disabled={!counts || counts.runs === 0 || removing}
          onClick={apply}
        >
          {removing ? "Removing…" : `Remove ${counted(counts?.runs ?? 0, `${tool} ${noun}`)}`}
        </button>
      </div>
    </dialog>
  );
}
