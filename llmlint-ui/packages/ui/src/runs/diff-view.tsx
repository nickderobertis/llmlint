import { type ReactNode, useMemo } from "react";
import { useRunDiff } from "../data/provider.tsx";
import type { HistoryDiff } from "../data/types.ts";
import type { DiffFocus, DiffPart } from "../diff/file.tsx";
import { changeText } from "../diff/file.tsx";
import type { DiffMark } from "../diff/marks.ts";
import { PatchView } from "../diff/patch.tsx";
import { shortCommit } from "../shared/format.ts";
import { Answered } from "../shared/parts.tsx";
import { cx, ExternalLink, type Styled } from "../shared/ui.tsx";
import { unavailableText } from "../shared/unavailable.ts";

/** Props of {@link DiffView}. */
export interface DiffViewProps extends Styled<DiffPart> {
  /** The diff; asked of the provider's source by `run` when absent. */
  diff?: HistoryDiff;
  /** The id of the run whose diff to show. */
  run?: string;
  /** Places to outline, each with a note under it. */
  marks?: readonly DiffMark[];
  /** The line to scroll to and focus. */
  focus?: DiffFocus | undefined;
  /** The source the run came through, named where its diff cannot be reached. */
  source?: string | undefined;
}

/** The change a run judged: readable at once, coloured after, its marked lines outlined and noted. */
export function DiffView({ diff, run, ...rest }: DiffViewProps): ReactNode {
  const asked = useRunDiff(diff ? undefined : run);
  return (
    <Answered given={diff} asked={asked} what="the diff">
      {(shown) => <Diff shown={shown} {...rest} />}
    </Answered>
  );
}

function Diff({
  shown,
  marks,
  focus,
  source,
  className,
  classNames,
}: Omit<DiffViewProps, "diff" | "run"> & { shown: HistoryDiff }): ReactNode {
  const located = useMemo(() => locate(shown, marks ?? []), [shown, marks]);
  const facts = shown.diff;
  return (
    <div className={cx("llmlint-view llmlint-diff-view", className)}>
      {facts?.base && facts.head ? (
        <p>
          <ExternalLink
            url={facts.compare_url}
            className="llmlint-code-text"
            label={`${shortCommit(facts.base)}…${shortCommit(facts.head)}, the whole change`}
          >
            {shortCommit(facts.base)}…{shortCommit(facts.head)}
          </ExternalLink>
        </p>
      ) : null}
      {shown.patch !== null ? (
        <PatchView
          patch={shown.patch}
          marks={located}
          focus={focus && { ...focus, path: pathIn(shown, focus.path) }}
          classNames={classNames}
        />
      ) : (
        <>
          <p>
            {shown.unavailable
              ? unavailableText(shown.unavailable, "diff’s text", source)
              : "This run judged whole files, so it has no diff."}
          </p>
          {facts ? (
            <ul className="llmlint-plain-list" aria-label="Files changed">
              {facts.files.map((file) => (
                <li key={file.path}>
                  <span className="llmlint-code-text">{file.path}</span>{" "}
                  <span className="llmlint-quiet">{changeText(file.added, file.removed)}</span>
                </li>
              ))}
            </ul>
          ) : null}
        </>
      )}
    </div>
  );
}

/** The path a diff has for `path`, which a judge names from the directory it ran in. */
export function pathIn(diff: Pick<HistoryDiff, "diff"> | undefined, path: string): string {
  const files = diff?.diff?.files.map((file) => file.path) ?? [];
  if (files.includes(path)) return path;
  const ending = files.filter((file) => file.endsWith(`/${path}`));
  return ending.length === 1 && ending[0] !== undefined ? ending[0] : path;
}

function locate(diff: HistoryDiff, marks: readonly DiffMark[]): readonly DiffMark[] {
  return marks.map((mark) => ({ ...mark, path: pathIn(diff, mark.path) }));
}
