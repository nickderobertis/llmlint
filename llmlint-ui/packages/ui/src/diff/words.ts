import { diffWordsWithSpace } from "diff";
import type { DiffLine } from "./parse.ts";

/** Some characters of a line, from `start` up to `end`. */
export interface Span {
  start: number;
  end: number;
}

/** A longer line is shown whole, uncompared. */
const LONGEST_COMPARED = 2_000;
/** A longer block of replaced lines is paired in order alone. */
const MOST_PAIRINGS = 2_500;

const wordsOf = (text: string) => text.match(/[\p{L}\p{N}_]+/gu) ?? [];

/** How much of the shorter line's words the other shares, from 0 to 1. */
function likeness(a: readonly string[], b: readonly string[]): number {
  if (a.length === 0 || b.length === 0) return 0;
  const left = new Map<string, number>();
  for (const word of a) left.set(word, (left.get(word) ?? 0) + 1);
  let shared = 0;
  for (const word of b) {
    const count = left.get(word) ?? 0;
    if (count > 0) {
      shared += 1;
      left.set(word, count - 1);
    }
  }
  return shared / Math.min(a.length, b.length);
}

/** Lines less alike than this were replaced whole, not edited. */
const ALIKE = 0.5;

/** Which removed line each added line replaces, in order and by likeness. */
function pairsOf(removed: readonly DiffLine[], added: readonly DiffLine[]): [DiffLine, DiffLine][] {
  const short = (line: DiffLine) => line.text.length <= LONGEST_COMPARED;
  const [old, now] = [removed.filter(short), added.filter(short)];
  const [oldWords, nowWords] = [old.map((line) => wordsOf(line.text)), now.map((line) => wordsOf(line.text))];
  const like = (i: number, j: number) => {
    const score = likeness(oldWords[i] ?? [], nowWords[j] ?? []);
    return score >= ALIKE ? score : 0;
  };
  const pair = (i: number, j: number): [DiffLine, DiffLine][] => {
    const [a, b] = [old[i], now[j]];
    return a && b ? [[a, b]] : [];
  };
  if (old.length * now.length > MOST_PAIRINGS) {
    return old.flatMap((_, i) => (i < now.length && like(i, i) > 0 ? pair(i, i) : []));
  }
  // The pairing whose likenesses add up to most, no two pairs crossing.
  const best = Array.from({ length: old.length + 1 }, () => new Float64Array(now.length + 1));
  const at = (i: number, j: number) => best[i]?.[j] ?? 0;
  for (let i = old.length - 1; i >= 0; i -= 1) {
    for (let j = now.length - 1; j >= 0; j -= 1) {
      const score = like(i, j);
      const row = best[i];
      if (row) row[j] = Math.max(at(i + 1, j), at(i, j + 1), score > 0 ? score + at(i + 1, j + 1) : 0);
    }
  }
  const pairs: [DiffLine, DiffLine][] = [];
  for (let i = 0, j = 0; i < old.length && j < now.length; ) {
    const score = like(i, j);
    if (score > 0 && at(i, j) === score + at(i + 1, j + 1)) {
      pairs.push(...pair(i, j));
      i += 1;
      j += 1;
    } else if (at(i, j) === at(i + 1, j)) i += 1;
    else j += 1;
  }
  return pairs;
}

/** The changed words of each line that replaced another, by line. A line replaced whole has none. */
export function changedWords(lines: readonly DiffLine[]): Map<DiffLine, Span[]> {
  const changed = new Map<DiffLine, Span[]>();
  for (let at = 0; at < lines.length; ) {
    const first = at;
    const removed: DiffLine[] = [];
    const added: DiffLine[] = [];
    for (let line = lines[at]; line?.kind === "removed"; line = lines[at]) at = removed.push(line) + first;
    for (let line = lines[at]; line?.kind === "added"; line = lines[at]) at = added.push(line) + first + removed.length;
    for (const [old, now] of pairsOf(removed, added)) {
      const [inOld, inNow]: [Span[], Span[]] = [[], []];
      let [oldAt, nowAt] = [0, 0];
      for (const part of diffWordsWithSpace(old.text, now.text)) {
        const { length } = part.value;
        if (part.removed) inOld.push({ start: oldAt, end: oldAt + length });
        if (part.added) inNow.push({ start: nowAt, end: nowAt + length });
        if (!part.added) oldAt += length;
        if (!part.removed) nowAt += length;
      }
      changed.set(old, inOld);
      changed.set(now, inNow);
    }
    if (removed.length === 0 && added.length === 0) at += 1;
  }
  return changed;
}
