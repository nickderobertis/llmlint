import { type ClipboardEvent, type ReactNode, useId, useMemo, useState } from "react";
import { counted } from "../shared/format.ts";
import { cx, type Styled } from "../shared/ui.tsx";
import { copiedText } from "./copy.ts";
import { DiffFileView, type DiffFocus, type DiffPart, MarkNote } from "./file.tsx";
import { covers, type DiffMark, excerpt, linesText } from "./marks.ts";
import { type FileDiff, parsePatch } from "./parse.ts";

/** Copying from a diff copies the diff's text alone: no number, note or word for a screen reader. */
function onCopy(event: ClipboardEvent<HTMLElement>): void {
  const selection = event.currentTarget.ownerDocument.getSelection();
  if (!selection || selection.isCollapsed) return;
  event.clipboardData.setData("text/plain", copiedText(selection.getRangeAt(0).cloneContents()));
  event.preventDefault();
}

const onFile = (mark: DiffMark, file: FileDiff) => mark.path === file.path || mark.path === file.from;

/** Whether the diff shows a line `mark` covers. */
export function isShown(files: readonly FileDiff[], mark: DiffMark): boolean {
  return files.some(
    (file) => onFile(mark, file) && file.hunks.some((hunk) => hunk.lines.some((line) => covers(mark, line))),
  );
}

/** A whole patch, file by file, with places outlined and noted. */
export function PatchView({
  patch,
  marks = [],
  focus,
  className,
  classNames,
}: Styled<DiffPart> & {
  patch: string;
  marks?: readonly DiffMark[];
  /** The line to scroll to and focus. */
  focus?: DiffFocus | undefined;
}): ReactNode {
  const files = useMemo(() => parsePatch(patch), [patch]);
  const elsewhere = marks.filter((mark) => !isShown(files, mark));
  return (
    <div className={cx("llmlint-diff", className)} onCopy={onCopy}>
      {files.map((file) => (
        <DiffFileView
          key={file.header.join("\n") || file.path}
          file={file}
          marks={marks.filter((mark) => onFile(mark, file))}
          focus={focus?.path === file.path ? focus : undefined}
          classNames={classNames}
        />
      ))}
      <Elsewhere marks={elsewhere} />
    </div>
  );
}

/** The places a diff holds no line of, each named in words. */
function Elsewhere({ marks }: { marks: readonly DiffMark[] }): ReactNode {
  if (marks.length === 0) return null;
  return (
    <section className="llmlint-diff-elsewhere" aria-label="Places outside this diff">
      <p className="llmlint-quiet">Outside this diff</p>
      {marks.map((mark) => (
        <MarkNote
          key={`${mark.path} ${mark.start.line} ${mark.title}`}
          mark={mark}
          place={`${mark.path}, ${linesText(mark)}`}
        />
      ))}
    </section>
  );
}

/** An excerpt is folded to this many lines. */
const FOLDED = 9;

/** The first `most` lines of `files`, and how many that leaves out. */
function fold(files: readonly FileDiff[], most: number): { files: FileDiff[]; left: number } {
  let room = most;
  let left = 0;
  const kept = files.flatMap((file) => {
    const hunks = file.hunks.flatMap((hunk) => {
      const lines = hunk.lines.slice(0, room);
      left += hunk.lines.length - lines.length;
      room -= lines.length;
      return lines.length > 0 ? [{ ...hunk, lines }] : [];
    });
    return hunks.length > 0 ? [{ ...file, hunks }] : [];
  });
  return { files: kept, left };
}

/** What of a patch an excerpt shows, folded until a person unfolds or opens it. */
function useExcerpt(
  patch: string,
  marks: readonly DiffMark[],
  covered: (path: string) => boolean,
  onOpen: ((open: boolean) => void) | undefined,
) {
  const [open, setOpen] = useState(false);
  const [unfolded, setUnfolded] = useState(false);
  const files = useMemo(() => parsePatch(patch), [patch]);
  const cut = useMemo(() => excerpt(files, marks, covered), [files, marks, covered]);
  // One line over the fold would only be traded for the button that shows it.
  const folded = unfolded ? { files: cut, left: 0 } : fold(cut, FOLDED);
  const shown = folded.left === 1 ? { files: cut, left: 0 } : folded;
  const whole = new Map(files.map((file) => [file.path, file]));
  const toggle = (next: boolean) => {
    setOpen(next);
    onOpen?.(next || unfolded);
  };
  const unfold = () => {
    setUnfolded(true);
    onOpen?.(true);
  };
  return { open, toggle, unfold, files, whole, shown };
}

/**
 * The lines of a patch that matter first: those its marks name, with two around them, or the first
 * change in a file `covered`. It is folded to a few lines, and opens to the whole patch.
 */
export function PatchExcerpt({
  patch,
  marks,
  covered,
  onOpen,
  className,
  classNames,
}: Styled<DiffPart> & {
  patch: string;
  marks: readonly DiffMark[];
  covered: (path: string) => boolean;
  /** Told when it is opened past its fold, or closed again. */
  onOpen?: ((open: boolean) => void) | undefined;
}): ReactNode {
  const { open, toggle, unfold, files, whole, shown } = useExcerpt(patch, marks, covered, onOpen);
  const id = useId();
  return (
    <div className={cx("llmlint-excerpt", className)}>
      <div id={id}>
        {open ? (
          <PatchView patch={patch} marks={marks} classNames={classNames} />
        ) : (
          <div className="llmlint-diff" onCopy={onCopy}>
            {shown.files.map((file) => (
              <DiffFileView
                key={file.path}
                file={file}
                whole={whole.get(file.path)}
                marks={marks.filter((mark) => onFile(mark, file))}
                classNames={classNames}
              />
            ))}
            {shown.left > 0 ? (
              <button type="button" className="llmlint-link" onClick={unfold}>
                Show {counted(shown.left, "more line")}
              </button>
            ) : null}
            <Elsewhere marks={marks.filter((mark) => !isShown(files, mark))} />
          </div>
        )}
      </div>
      <button
        type="button"
        className="llmlint-link"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => toggle(!open)}
      >
        {open ? "Show less" : "Whole diff"}
      </button>
    </div>
  );
}
