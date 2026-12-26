import { type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { counted, formatNumber } from "../shared/format.ts";
import { Glyph } from "../shared/glyph.tsx";
import { cx, type PartClassNames } from "../shared/ui.tsx";
import { colourFile, type Token, tooLarge } from "./colour.ts";
import { ASIDE } from "./copy.ts";
import { covers, type DiffMark, isRange, rangeOn, rangeText } from "./marks.ts";
import type { DiffLine, FileDiff } from "./parse.ts";
import { changedWords, type Span } from "./words.ts";

/** The parts of a diff a consumer can class. */
export type DiffPart = "file" | "path" | "line" | "note";

/** A line a view is led to. */
export interface DiffFocus {
  path: string;
  line: number;
}

const SIGN = { added: "+", removed: "-", context: " " } as const;

/** What a row shows: a line, or the gap before a hunk. */
type Row = { line: DiffLine } | { gap: string; top: boolean };

/** This many rows are drawn at once; the rest of a longer file as plain text until near. */
const CHUNK = 120;
const DRAWN_AT_ONCE = 3 * CHUNK;

/** Whether a hunk begins with its file's first line, so that no line above it is left out. */
const startsFile = ({ lines: [first] }: FileDiff["hunks"][number]) =>
  (first?.before ?? 1) === 1 && (first?.after ?? 1) === 1;

/** The rows of a file in chunks, no block of changed lines split unless it is itself long. */
function chunksOf(file: FileDiff): Row[][] {
  // An excerpt's first lines have no header of the diff's own, and nothing above them to say so of.
  const rows: Row[] = file.hunks.flatMap((hunk, index) => [
    ...(hunk.header || index > 0 ? [{ gap: hunk.header, top: startsFile(hunk) }] : []),
    ...hunk.lines.map((line) => ({ line })),
  ]);
  const chunks: Row[][] = [];
  const settled = (row: Row | undefined) => !row || "gap" in row || row.line.kind === "context";
  for (let at = 0; at < rows.length; ) {
    let end = Math.min(at + CHUNK, rows.length);
    while (end < rows.length && end - at < 2 * CHUNK && !settled(rows[end])) end += 1;
    chunks.push(rows.slice(at, end));
    at = end;
  }
  return chunks;
}

/** The colours of `source`, read once `root` is near the screen; none before that, or where it stays plain. */
function useColours(root: { current: HTMLElement | null }, source: FileDiff) {
  const [near, setNear] = useState(false);
  useNear(root, near, () => setNear(true));
  const [colours, setColours] = useState<Map<DiffLine, Token[]>>();
  useEffect(() => {
    if (!near) return;
    const leaving = new AbortController();
    colourFile(source, leaving.signal).then(
      (found) => found && !leaving.signal.aborted && setColours(found),
      // A grammar that did not load leaves the text plain, as an unknown language does.
      () => undefined,
    );
    return () => leaving.abort();
  }, [near, source]);
  return { colours };
}

/** One file of a diff: readable as plain text at once, and coloured once it is near the screen. */
export function DiffFileView({
  file,
  marks,
  focus,
  heading = true,
  whole,
  classNames,
}: {
  file: FileDiff;
  /** The marks on this file. */
  marks: readonly DiffMark[];
  focus?: DiffFocus | undefined;
  heading?: boolean;
  /** The file these lines are cut from, which is what colours them; itself where they are not. */
  whole?: FileDiff | undefined;
  classNames?: PartClassNames<DiffPart> | undefined;
}): ReactNode {
  const chunks = useMemo(() => chunksOf(file), [file]);
  const drawn = chunks.length * CHUNK <= DRAWN_AT_ONCE;
  const root = useRef<HTMLElement>(null);
  const source = whole ?? file;
  const { colours } = useColours(root, source);
  const plain = tooLarge(source);
  return (
    <section
      ref={root}
      className={cx("llmlint-diff-file", classNames?.file)}
      aria-label={file.path}
      data-coloured={colours ? "" : undefined}
    >
      {heading ? (
        <p className="llmlint-diff-heading" data-llmlint-row="" data-llmlint-copy={file.header.join("\n")}>
          <span className={cx("llmlint-code-text llmlint-diff-path", classNames?.path)}>
            {file.from ? `${file.from} → ${file.path}` : file.path}
          </span>{" "}
          <span className="llmlint-quiet">{changeText(file.added, file.removed)}</span>
        </p>
      ) : null}
      {plain ? (
        <p className="llmlint-quiet llmlint-diff-plain">
          {plain === "file"
            ? "This file is too large to colour, so it is plain."
            : "A line too long to colour is plain."}
        </p>
      ) : null}
      {file.hunks.length === 0 ? (
        <p className="llmlint-quiet">{emptyText(file)}</p>
      ) : (
        <div className="llmlint-diff-lines">
          {chunks.map((rows, index) => (
            <Chunk
              // biome-ignore lint/suspicious/noArrayIndexKey: a file's chunks never move among themselves
              key={index}
              rows={rows}
              first={index === 0}
              drawn={drawn || index === 0}
              marks={marks}
              focus={focus}
              colours={colours}
              classNames={classNames}
            />
          ))}
        </div>
      )}
    </section>
  );
}

/** `+31 −4`. */
export function changeText(added: number | null, removed: number | null): string {
  return added === null || removed === null ? "lines not counted" : `+${formatNumber(added)} −${formatNumber(removed)}`;
}

function emptyText(file: FileDiff): string {
  if (file.header.some((line) => line.startsWith("Binary files") || line.startsWith("GIT binary")))
    return "Binary file";
  return file.from ? "Moved, with no line changed" : "No line changed";
}

/** Tell `reached` once when `target` comes within a screen or so of being seen. */
function useNear(target: { current: HTMLElement | null }, done: boolean, reached: () => void): void {
  const report = useRef(reached);
  report.current = reached;
  useEffect(() => {
    if (done || !target.current) return;
    if (typeof IntersectionObserver === "undefined") {
      report.current();
      return;
    }
    const seen = new IntersectionObserver(
      (entries) => entries.some((entry) => entry.isIntersecting) && report.current(),
      { rootMargin: "800px 0px" },
    );
    seen.observe(target.current);
    return () => seen.disconnect();
  }, [done, target]);
}

const rowText = (row: Row) => ("gap" in row ? row.gap : lineText(row.line));
const lineText = (line: DiffLine) =>
  `${SIGN[line.kind]}${line.text}${line.unended ? "\n\\ No newline at end of file" : ""}`;

/** Whether a chunk is drawn line by line, which it is once near or wanted, and then its changed words. */
function useChunk(rows: readonly Row[], drawn: boolean, marks: readonly DiffMark[], focus: DiffFocus | undefined) {
  const wanted = useMemo(
    () =>
      rows.some(
        (row) => "line" in row && (row.line.after === focus?.line || marks.some((mark) => covers(mark, row.line))),
      ),
    [rows, marks, focus],
  );
  const [near, setNear] = useState(drawn);
  const text = useRef<HTMLPreElement>(null);
  const show = near || wanted;
  useNear(text, show, () => setNear(true));
  const changed = useMemo(
    () => (show ? changedWords(rows.map((row) => ("gap" in row ? GAP : row.line))) : undefined),
    [show, rows],
  );
  return { show, changed, text };
}

function Chunk({
  rows,
  first,
  drawn,
  marks,
  focus,
  colours,
  classNames,
}: {
  rows: readonly Row[];
  first: boolean;
  drawn: boolean;
  marks: readonly DiffMark[];
  focus: DiffFocus | undefined;
  colours: Map<DiffLine, Token[]> | undefined;
  classNames: PartClassNames<DiffPart> | undefined;
}): ReactNode {
  const { show, changed, text } = useChunk(rows, drawn, marks, focus);
  if (!show) {
    return (
      <pre ref={text} className="llmlint-diff-far" data-llmlint-row="">
        {rows.map(rowText).join("\n")}
      </pre>
    );
  }
  return rows.map((row, index) => {
    if ("gap" in row) {
      if (row.top) return <div key={row.gap} data-llmlint-row="" data-llmlint-copy={row.gap} />;
      return (
        <div
          key={`gap ${row.gap}`}
          className="llmlint-diff-gap"
          data-first={first && index === 0 ? "" : undefined}
          {...(row.gap ? { "data-llmlint-row": "", "data-llmlint-copy": row.gap } : ASIDE)}
        >
          <span aria-hidden="true">⋯</span>
          <span className="llmlint-visually-hidden">Lines not shown</span> {row.gap.replace(/^@@[^@]*@@ ?/, "")}
        </div>
      );
    }
    const { line } = row;
    return (
      <LineView
        key={`${line.before ?? ""} ${line.after ?? ""}`}
        line={line}
        marks={marks}
        focus={focus && line.after === focus.line ? focus : undefined}
        changed={changed?.get(line) ?? []}
        tokens={colours?.get(line) ?? []}
        classNames={classNames}
      />
    );
  });
}

/** Stands between two hunks' lines, so a block of changes never runs across. */
const GAP: DiffLine = { kind: "context", text: "", before: undefined, after: undefined, unended: false };

/** A line’s marks and changed words, and the element that is scrolled to and focused when it is the one to show. */
function useLine(line: DiffLine, marks: readonly DiffMark[], focus: DiffFocus | undefined, changed: readonly Span[]) {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!focus || !root.current) return;
    root.current.scrollIntoView({ block: "center" });
    root.current.focus({ preventScroll: true });
  }, [focus]);
  const here = marks.filter((mark) => covers(mark, line));
  const number = line.after ?? line.before;
  const ranges = here.filter(isRange).map((mark) => ({ ...rangeOn(mark, line), tone: mark.tone }));
  const numberOf = (mark: DiffMark) => (mark.side === "before" ? line.before : line.after);
  const words = changed.map(({ start, end }) => line.text.slice(start, end).trim()).filter(Boolean);
  return { root, here, number, numberOf, ranges, words };
}

function LineView({
  line,
  marks,
  focus,
  changed,
  tokens,
  classNames,
}: {
  line: DiffLine;
  marks: readonly DiffMark[];
  /** Set when this is the line to show; a new one scrolls here again. */
  focus: DiffFocus | undefined;
  changed: readonly Span[];
  tokens: readonly Token[];
  classNames: PartClassNames<DiffPart> | undefined;
}): ReactNode {
  const { root, here, number, numberOf, ranges, words } = useLine(line, marks, focus, changed);
  return (
    <>
      <div
        ref={root}
        className={cx("llmlint-diff-line", classNames?.line)}
        data-llmlint-row=""
        data-kind={line.kind}
        data-line={number}
        data-focused={focus ? "" : undefined}
        tabIndex={focus ? -1 : undefined}
      >
        <span className="llmlint-diff-number" aria-hidden="true" {...ASIDE}>
          {number}
        </span>
        <span className="llmlint-visually-hidden" {...ASIDE}>
          {`Line ${number}${line.kind === "context" ? "" : `, ${line.kind}`}. `}
          {words.length > 0 ? `${line.kind === "added" ? "Added" : "Removed"} words: ${words.join(", ")}. ` : ""}
        </span>
        <code className="llmlint-diff-code">
          <span className="llmlint-diff-sign" aria-hidden="true">
            {SIGN[line.kind]}
          </span>
          <Code line={line} ranges={ranges} changed={changed} tokens={tokens} />
          {line.unended ? <span className="llmlint-quiet">{"\n\\ No newline at end of file"}</span> : null}
        </code>
        {here
          .filter((mark) => !isRange(mark))
          .map((mark, depth) => (
            <span
              key={`${mark.tone} ${mark.title}`}
              className="llmlint-diff-outline"
              data-tone={mark.tone}
              data-depth={Math.min(depth, 2)}
              data-first={numberOf(mark) === mark.start.line ? "" : undefined}
              data-last={numberOf(mark) === mark.end.line ? "" : undefined}
              aria-hidden="true"
              {...ASIDE}
            />
          ))}
      </div>
      {here
        .filter((mark) => numberOf(mark) === mark.end.line)
        .map((mark) => (
          <MarkNote key={`${mark.tone} ${mark.title} ${mark.note}`} mark={mark} className={classNames?.note} />
        ))}
    </>
  );
}

/** What stands under a marked place, or for one the diff does not show. */
export function MarkNote({
  mark,
  place,
  className,
}: {
  mark: DiffMark;
  /** Where the place is, for a mark the diff holds no line of. */
  place?: string;
  className?: string | undefined;
}): ReactNode {
  return (
    <div className={cx("llmlint-diff-note", className)} data-tone={mark.tone} role="note" {...ASIDE}>
      <Glyph shape={mark.tone} />
      <div>
        <strong>{mark.title}</strong>
        {isRange(mark) ? <span className="llmlint-quiet"> {rangeText(mark)}</span> : null}
        {place ? <span className="llmlint-quiet"> {place}</span> : null}
        {mark.note ? <p>{mark.note}</p> : null}
      </div>
    </div>
  );
}

/** A line's characters, in stretches that one range, one change and one token hold whole. */
function Code({
  line,
  ranges,
  changed,
  tokens,
}: {
  line: DiffLine;
  ranges: readonly (Span & { tone: DiffMark["tone"] })[];
  changed: readonly Span[];
  tokens: readonly Token[];
}): ReactNode {
  const { text } = line;
  const plain = (within: Span): ReactNode[] =>
    split(within, tokens).map<ReactNode>(({ start, end, by }) =>
      by ? (
        <span key={start} className={`llmlint-code-${by.kind}`}>
          {text.slice(start, end)}
        </span>
      ) : (
        text.slice(start, end)
      ),
    );
  const Change = line.kind === "removed" ? "del" : "ins";
  const worded = (within: Span): ReactNode[] =>
    split(within, changed).flatMap<ReactNode>((span) =>
      span.by
        ? [
            <Change key={span.start} className="llmlint-diff-word">
              {plain(span)}
            </Change>,
          ]
        : plain(span),
    );
  const outlined = (within: Span, [range, ...rest]: typeof ranges): ReactNode[] =>
    range
      ? split(within, [range]).flatMap<ReactNode>((span) =>
          span.by
            ? [
                <span key={`${span.start} ${range.tone}`} className="llmlint-diff-range" data-tone={range.tone}>
                  {outlined(span, rest)}
                </span>,
              ]
            : outlined(span, rest),
        )
      : worded(within);
  return <>{outlined({ start: 0, end: text.length }, ranges)}</>;
}

/** `within` cut at the edges of `spans`, each piece with the span it lies in. */
function split<T extends Span>(within: Span, spans: readonly T[]): (Span & { by?: T })[] {
  const pieces: (Span & { by?: T })[] = [];
  let at = within.start;
  for (const by of spans) {
    const start = Math.max(by.start, at);
    const end = Math.min(by.end, within.end);
    if (end <= start) continue;
    if (start > at) pieces.push({ start: at, end: start });
    pieces.push({ start, end, by });
    at = end;
  }
  if (at < within.end) pieces.push({ start: at, end: within.end });
  return pieces;
}

/** `2 files, +31 −4`. */
export function filesText(files: readonly { added: number | null; removed: number | null }[]): string {
  const sum = (of: "added" | "removed") => files.reduce((total, file) => total + (file[of] ?? 0), 0);
  return `${counted(files.length, "file")}, ${changeText(sum("added"), sum("removed"))}`;
}
