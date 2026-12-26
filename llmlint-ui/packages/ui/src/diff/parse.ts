/** One line of a diff's hunk. */
export interface DiffLine {
  kind: "added" | "removed" | "context";
  /** The line itself, without its marker. */
  text: string;
  /** Its number before the change; `undefined` on an added line. */
  before: number | undefined;
  /** Its number after the change; `undefined` on a removed line. */
  after: number | undefined;
  /** Whether the diff says no newline ends the file here. */
  unended: boolean;
}

/** A run of consecutive lines a diff shows. */
export interface Hunk {
  /** Its `@@` line as the diff has it; empty for lines cut out of a hunk. */
  header: string;
  lines: DiffLine[];
}

/** What a diff says of one file. */
export interface FileDiff {
  /** The file's path after the change, or before it where it was removed. */
  path: string;
  /** Its path before, where the change moved it. */
  from: string | undefined;
  /** The lines that introduce it, as the diff has them. */
  header: string[];
  hunks: Hunk[];
  added: number;
  removed: number;
}

/** A path as git writes it, quoted when it holds unusual characters: octal escapes are bytes. */
function unquoted(path: string): string {
  if (!path.startsWith('"')) return path;
  const bytes: number[] = [];
  const inner = path.slice(1, path.lastIndexOf('"'));
  const escapes: Record<string, string> = { n: "\n", t: "\t", r: "\r", '"': '"', "\\": "\\" };
  for (const [part, octal, letter] of inner.matchAll(/\\([0-7]{3})|\\(.)|[^\\]+/gs)) {
    if (octal) bytes.push(Number.parseInt(octal, 8));
    else bytes.push(...new TextEncoder().encode(letter ? (escapes[letter] ?? letter) : part));
  }
  return new TextDecoder().decode(new Uint8Array(bytes));
}

/** The path of a `---` or `+++` line, without git's `a/` or `b/`; nothing for `/dev/null`. */
function pathOf(line: string): string | undefined {
  const path = unquoted(line.slice(4).replace(/\t.*$/, ""));
  return path === "/dev/null" ? undefined : path.replace(/^[ab]\//, "");
}

/** The path of a `diff --git` line, for a file no other line names: both sides are then the same. */
function gitPath(line: string): string {
  const paths = line.slice("diff --git ".length);
  if (paths.startsWith('"')) return unquoted(paths).replace(/^a\//, "");
  return paths.slice(0, (paths.length - 1) / 2).replace(/^a\//, "");
}

const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;

/** The files of a unified diff, as git writes one. */
export function parsePatch(patch: string): FileDiff[] {
  const files: FileDiff[] = [];
  let file: FileDiff | undefined;
  const lines = patch.split("\n");
  if (lines.at(-1) === "") lines.pop();
  const open = (path: string): FileDiff => {
    const opened = { path, from: undefined, header: [], hunks: [], added: 0, removed: 0 };
    files.push(opened);
    return opened;
  };
  for (let at = 0; at < lines.length; at += 1) {
    const line = lines[at] ?? "";
    const range = HUNK.exec(line);
    if (range && file) {
      let [before, after] = [Number(range[1]), Number(range[3])];
      let [beforeLeft, afterLeft] = [Number(range[2] ?? 1), Number(range[4] ?? 1)];
      const hunk: Hunk = { header: line, lines: [] };
      file.hunks.push(hunk);
      // The counts, not the markers, end a hunk: a removed `-- x` reads as a file's header.
      while (at + 1 < lines.length) {
        const next = lines[at + 1] ?? "";
        if (next.startsWith("\\")) {
          const last = hunk.lines.at(-1);
          if (last) last.unended = true;
          at += 1;
          continue;
        }
        if (beforeLeft <= 0 && afterLeft <= 0) break;
        const text = next.slice(1);
        if (next.startsWith("+")) {
          hunk.lines.push({ kind: "added", text, before: undefined, after, unended: false });
          file.added += 1;
          after += 1;
          afterLeft -= 1;
        } else if (next.startsWith("-")) {
          hunk.lines.push({ kind: "removed", text, before, after: undefined, unended: false });
          file.removed += 1;
          before += 1;
          beforeLeft -= 1;
        } else if (next !== "" && !next.startsWith(" ")) {
          // No line of a hunk: the patch was cut short, and what follows is not to be read as code.
          break;
        } else {
          hunk.lines.push({ kind: "context", text, before, after, unended: false });
          before += 1;
          after += 1;
          beforeLeft -= 1;
          afterLeft -= 1;
        }
        at += 1;
      }
      continue;
    }
    if (line.startsWith("diff --git ")) file = open(gitPath(line));
    else if (line.startsWith("--- ") && (!file || file.hunks.length > 0)) file = open("");
    if (!file) continue;
    file.header.push(line);
    if (line.startsWith("--- ")) file.path = pathOf(line) ?? file.path;
    else if (line.startsWith("+++ ")) {
      const path = pathOf(line);
      if (path !== undefined && path !== file.path) [file.from, file.path] = [file.path || undefined, path];
    } else if (line.startsWith("rename from ")) file.from = unquoted(line.slice("rename from ".length));
    else if (line.startsWith("rename to ")) file.path = unquoted(line.slice("rename to ".length));
  }
  return files.map((each) => (each.from === each.path || isNew(each) ? { ...each, from: undefined } : each));
}

const isNew = (file: FileDiff) => file.header.some((line) => line.startsWith("new file mode"));
