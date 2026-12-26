import type { DiffLine, FileDiff, Hunk } from "./parse.ts";
import type { Span } from "./words.ts";

/** One end of a marked place, counted from 1; with no `column` the place is whole lines. */
export interface MarkEnd {
  line: number;
  column: number | null;
}

/** A place in a diff to outline, with a note under it. */
export interface DiffMark {
  path: string;
  /** Which side of the change its lines are counted on; after it by default. */
  side?: "after" | "before" | undefined;
  start: MarkEnd;
  end: MarkEnd;
  /** Its look: `fail` and `pass` for a judge's word, `accent` for a person's, `past` for one from
   * before. */
  tone: "fail" | "pass" | "accent" | "past";
  title: string;
  note?: string | null | undefined;
}

const numberOn = (line: DiffLine, mark: Pick<DiffMark, "side">) => (mark.side === "before" ? line.before : line.after);

/** Whether `line` is one `mark` covers. */
export function covers(mark: DiffMark, line: DiffLine): boolean {
  const number = numberOn(line, mark);
  return number !== undefined && number >= mark.start.line && number <= mark.end.line;
}

/** Whether `mark` is a range of characters rather than whole lines. */
export const isRange = (mark: DiffMark) => mark.start.column !== null && mark.end.column !== null;

/** Where in `text` the character counted `column` from 1 begins; a column counts whole characters. */
function offset(text: string, column: number): number {
  let [at, left] = [0, column - 1];
  for (const character of text) {
    if (left <= 0) break;
    at += character.length;
    left -= 1;
  }
  return at;
}

/** The characters of `line` a range covers, its last one included. */
export function rangeOn(mark: DiffMark, line: DiffLine): Span {
  const number = numberOn(line, mark);
  const { start, end } = mark;
  return {
    start: number === start.line && start.column !== null ? offset(line.text, start.column) : 0,
    end: number === end.line && end.column !== null ? offset(line.text, end.column + 1) : line.text.length,
  };
}

/** `line 4`, `lines 4–6`. */
export function linesText(mark: Pick<DiffMark, "start" | "end">): string {
  return mark.start.line === mark.end.line ? `line ${mark.start.line}` : `lines ${mark.start.line}–${mark.end.line}`;
}

/** A range as its note gives it: `Line 4, characters 13–17`. */
export function rangeText(mark: DiffMark): string {
  const { start, end } = mark;
  const side = mark.side === "before" ? ", before the change" : "";
  if (start.line !== end.line)
    return `Line ${start.line}, character ${start.column} to line ${end.line}, character ${end.column}${side}`;
  if (start.column === end.column) return `Line ${start.line}, character ${start.column}${side}`;
  return `Line ${start.line}, characters ${start.column}–${end.column}${side}`;
}

/** Lines `from` to `to` of a hunk, as one of their own. */
function cut(hunk: Hunk, from: number, to: number): Hunk {
  return { header: "", lines: hunk.lines.slice(from, to + 1) };
}

/** How far from `at` reaches `context` lines of the side `mark` is on; the other side's lines between are taken along. */
function reach(lines: readonly DiffLine[], at: number, step: -1 | 1, mark: Pick<DiffMark, "side">, context: number) {
  let [index, left] = [at, context];
  for (let line = lines[index + step]; left > 0 && line; line = lines[index + step]) {
    index += step;
    if (numberOn(line, mark) !== undefined) left -= 1;
  }
  return index;
}

/**
 * The part of a diff to show first: the lines `marks` name with `context` lines around them, or,
 * where they name none it holds, the first change in a file `covered`.
 */
export function excerpt(
  files: readonly FileDiff[],
  marks: readonly DiffMark[],
  covered: (path: string) => boolean,
  context = 2,
): FileDiff[] {
  const marked = files.flatMap((file) => {
    const here = marks.filter((mark) => mark.path === file.path || mark.path === file.from);
    const hunks = file.hunks.flatMap((hunk) => {
      const spans: Span[] = [];
      for (const mark of here) {
        const first = hunk.lines.findIndex((line) => covers(mark, line));
        if (first < 0) continue;
        const last = hunk.lines.findLastIndex((line) => covers(mark, line));
        spans.push({
          start: reach(hunk.lines, first, -1, mark, context),
          end: reach(hunk.lines, last, 1, mark, context),
        });
      }
      spans.sort((a, b) => a.start - b.start);
      const joined: Span[] = [];
      for (const span of spans) {
        const last = joined.at(-1);
        if (last && span.start <= last.end + 1) last.end = Math.max(last.end, span.end);
        else joined.push({ ...span });
      }
      return joined.map(({ start, end }) => cut(hunk, start, end));
    });
    return hunks.length > 0 ? [{ ...file, hunks }] : [];
  });
  if (marked.length > 0) return marked;
  const changed = files.filter((file) => file.hunks.length > 0);
  const file = changed.find((each) => covered(each.path)) ?? changed[0];
  const hunk = file?.hunks[0];
  if (!file || !hunk) return [];
  const first = hunk.lines.findIndex((line) => line.kind !== "context");
  let last = first;
  while (hunk.lines[last + 1] && hunk.lines[last + 1]?.kind !== "context") last += 1;
  return [{ ...file, hunks: [cut(hunk, Math.max(0, first - context), last + context)] }];
}

/** Whether a path is one a rule's globs cover, reading them as llmlint does: `*` crosses folders. */
export function globMatcher(files: { include: readonly string[]; exclude: readonly string[] } | undefined) {
  if (!files) return () => true;
  const [include, exclude] = [files.include.map(expression), files.exclude.map(expression)];
  return (path: string) => include.some((glob) => glob.test(path)) && !exclude.some((glob) => glob.test(path));
}

function expression(glob: string): RegExp {
  let depth = 0;
  const source = glob.replace(/\*\*\/|\/\*\*$|\*+|\?|\[!?[^\]]+\]|[{},]|[.+^$()|\\/]/g, (part) => {
    if (part === "**/") return "(?:.*/)?";
    if (part === "/**") return "/.*";
    if (part.startsWith("*")) return ".*";
    if (part === "?") return ".";
    if (part.startsWith("[")) return part.replace("[!", "[^").replaceAll("\\", "\\\\");
    if (part === "{") {
      depth += 1;
      return "(?:";
    }
    if (part === "}") {
      depth -= 1;
      return ")";
    }
    if (part === ",") return depth > 0 ? "|" : ",";
    return `\\${part}`;
  });
  try {
    return new RegExp(`^${source}$`, "u");
  } catch {
    // A pattern no expression says matches nothing, which leaves the first change of any file.
    return /(?!)/;
  }
}
