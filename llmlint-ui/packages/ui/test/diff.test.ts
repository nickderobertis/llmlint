// The parts of a diff that no browser is needed to judge: reading a patch, pairing its lines,
// choosing an excerpt and matching a rule's globs.
import { expect, test } from "bun:test";
import { filePatch, PAYMENT_PATCH, UNLINED } from "@llmlint/ui-fixtures";
import { colourFile, languageEndings, tooLarge } from "../src/diff/colour.ts";
import { copiedText } from "../src/diff/copy.ts";
import { type DiffMark, excerpt, globMatcher } from "../src/diff/marks.ts";
import { type FileDiff, parsePatch } from "../src/diff/parse.ts";
import { changedWords } from "../src/diff/words.ts";

const only = (patch: string): FileDiff => {
  const [file, ...rest] = parsePatch(patch);
  if (!file || rest.length > 0) throw new Error("the patch is of one file");
  return file;
};

test("a patch reads as its files, lines and numbers, whatever its lines look like", () => {
  const file = only(PAYMENT_PATCH);
  expect([file.path, file.added, file.removed]).toEqual(["src/checkout/payment.tsx", 8, 2]);
  expect(file.hunks[1]?.lines[2]).toMatchObject({ kind: "added", after: 86, before: undefined });
  // A removed line that reads like a file's header, and a file that no newline ends.
  const tricky = only(
    "--- a/x.sql\n+++ b/x.sql\n@@ -1,2 +1 @@\n--- a comment\n-old\n\\ No newline at end of file\n+++ new\n",
  );
  expect(tricky.hunks[0]?.lines.map(({ text, unended }) => [text, unended])).toEqual([
    ["-- a comment", false],
    ["old", true],
    ["++ new", false],
  ]);
});

test("a patch cut short reads as far as its lines go", () => {
  const file = only("--- a/x.ts\n+++ b/x.ts\n@@ -1,9 +1,9 @@\n one\n\n+two\ntruncated by a mail server\n");
  expect(file.hunks[0]?.lines.map((line) => line.text)).toEqual(["one", "", "two"]);
});

test("a patch names files moved, added, removed, binary and with unusual names", () => {
  const files = parsePatch(
    [
      "diff --git a/old.ts b/new.ts\nsimilarity index 100%\nrename from old.ts\nrename to new.ts",
      "diff --git a/logo.png b/logo.png\nBinary files a/logo.png and b/logo.png differ",
      "diff --git a/added.ts b/added.ts\nnew file mode 100644\n--- /dev/null\n+++ b/added.ts\n@@ -0,0 +1 @@\n+x",
      "diff --git a/gone.ts b/gone.ts\ndeleted file mode 100644\n--- a/gone.ts\n+++ /dev/null\n@@ -1 +0,0 @@\n-x",
      'diff --git "a/caf\\303\\251.ts" "b/caf\\303\\251.ts"\n--- "a/caf\\303\\251.ts"\n+++ "b/caf\\303\\251.ts"\n@@ -1 +1 @@\n-x\n+y\n',
    ].join("\n"),
  );
  expect(files.map(({ path, from }) => [path, from])).toEqual([
    ["new.ts", "old.ts"],
    ["logo.png", undefined],
    ["added.ts", undefined],
    ["gone.ts", undefined],
    ["café.ts", undefined],
  ]);
});

test("a file no `---` or `+++` line names has the name git gives it, quoted or not", () => {
  const files = parsePatch(UNLINED.map(({ patch }) => patch).join(""));
  expect(files.map(({ path, from }) => [path, from])).toEqual(UNLINED.map(({ path, from }) => [path, from]));
});

test("replaced lines pair by likeness and in order, and those unlike are left whole", () => {
  const marked = (removed: string[], added: string[]) => {
    const lines = [...removed.map((text) => `-${text}`), ...added.map((text) => `+${text}`)];
    const { hunks } = only(filePatch("a.ts", { before: 1, after: 1, lines }));
    const changed = changedWords(hunks[0]?.lines ?? []);
    return [...changed].map(([line, spans]) => [line.text, spans.map(({ start, end }) => line.text.slice(start, end))]);
  };
  expect(marked(["let a = one;", "let b = two;"], ["log();", "let b = three;"])).toEqual([
    ["let b = two;", ["two"]],
    ["let b = three;", ["three"]],
  ]);
  expect(marked(["for (const x of xs) go(x);"], ["await store.save();"])).toEqual([]);
  expect(marked(["{"], ["}"])).toEqual([]);
  expect(marked(["x".repeat(3_000)], ["x".repeat(3_000)])).toEqual([]);
  // A long block is paired line by line.
  const many = (word: string) => Array.from({ length: 60 }, (_, index) => `set(${word}, ${index});`);
  expect(marked(many("one"), many("two"))).toHaveLength(120);
});

test("an excerpt takes each place with two lines around it, joins near ones, and falls to the first covered change", () => {
  const lines = Array.from({ length: 30 }, (_, index) => `+line ${index + 1}`);
  const files = parsePatch(
    filePatch("notes.md", { before: 1, after: 1, lines: ["+a note"] }) +
      filePatch("src/a.ts", { before: 0, after: 1, lines }),
  );
  const mark = (line: number): DiffMark => ({
    path: "src/a.ts",
    start: { line, column: null },
    end: { line, column: null },
    tone: "fail",
    title: "",
  });
  const shown = (marks: DiffMark[]) =>
    excerpt(files, marks, globMatcher({ include: ["src/**"], exclude: [] })).map(({ path, hunks }) => [
      path,
      hunks.map((hunk) => hunk.lines.map((line) => line.after)),
    ]);
  expect(shown([mark(5), mark(8), mark(20)])).toEqual([
    [
      "src/a.ts",
      [
        [3, 4, 5, 6, 7, 8, 9, 10],
        [18, 19, 20, 21, 22],
      ],
    ],
  ]);
  expect(shown([])).toEqual([["src/a.ts", [Array.from({ length: 30 }, (_, index) => index + 1)]]]);
  expect(shown([mark(99)])[0]?.[0]).toBe("src/a.ts");
  expect(excerpt([], [], () => true)).toEqual([]);
});

test("globs cover what llmlint's own matcher does", async () => {
  // llmlint's e2e suite holds the same examples to the built binary.
  const examples: { glob: string; covers: string[]; leaves: string[] }[] = await Bun.file(
    new URL("../../../../tests/e2e/file_globs.json", import.meta.url),
  ).json();
  for (const { glob, covers, leaves } of examples) {
    const covered = globMatcher({ include: [glob], exclude: [] });
    expect(
      covers.filter((path) => !covered(path)),
      glob,
    ).toEqual([]);
    expect(leaves.filter(covered), glob).toEqual([]);
  }
  const tested = globMatcher({ include: ["**/*"], exclude: ["**/*.test.*"] });
  expect([tested("a.ts"), tested("a.test.ts")]).toEqual([true, false]);
  expect(globMatcher({ include: ["[z-a]"], exclude: [] })("b")).toBe(false);
  expect(globMatcher(undefined)("anything")).toBe(true);
});

test("a file is coloured by its language, and not one that is unknown, too large or no longer wanted", async () => {
  const signal = new AbortController().signal;
  const file = only(filePatch("a.py", { before: 1, after: 1, lines: ["-x = 'a & b'", "+x = 2", " # why"] }));
  const colours = await colourFile(file, signal);
  expect(
    [...(colours ?? [])].map(([line, tokens]) =>
      tokens.map((token) => [token.kind, line.text.slice(token.start, token.end)]),
    ),
  ).toEqual([[["string", "'a & b'"]], [["comment", "# why"]], [["number", "2"]]]);
  expect(await colourFile({ ...file, path: "a.unknown" }, signal)).toBeUndefined();
  const large = only(filePatch("a.ts", { before: 0, after: 1, lines: Array(4_000).fill(`+${"word ".repeat(10)}`) }));
  expect(tooLarge(large)).toBe("file");
  const leaving = new AbortController();
  leaving.abort();
  const long = only(filePatch("a.ts", { before: 0, after: 1, lines: Array(3_000).fill("+const word = `text here`;") }));
  expect(await colourFile(long, leaving.signal)).toBeUndefined();
  expect(await colourFile(large, signal)).toBeUndefined();
});

test("a copy of a diff keeps its own text and drops what is shown beside it", () => {
  const holder = document.createElement("template");
  holder.innerHTML = [
    '<p data-llmlint-row="" data-llmlint-copy="@@ -1 +1 @@">⋯</p>',
    '<div data-llmlint-row=""><i data-llmlint-aside="">12</i><code>+new</code></div>',
    '<div data-llmlint-aside="">a note</div><pre data-llmlint-row=""> kept\n-old</pre>',
  ].join("");
  expect(copiedText(holder.content)).toBe("@@ -1 +1 @@\n+new\n kept\n-old");
  holder.innerHTML = 'part of <i data-llmlint-aside="">12</i>a line';
  expect(copiedText(holder.content)).toBe("part of a line");
});

test("every language's grammar loads and colours a file of each of its endings", async () => {
  const { signal } = new AbortController();
  const endings = languageEndings();
  expect(endings.length).toBeGreaterThan(50);
  const [file] = parsePatch(filePatch("a", { before: 1, after: 1, lines: ['+x = "a" # 1 // 2 /* 3 */ <b>4</b>'] }));
  if (!file) throw new Error("the patch is of one file");
  for (const ending of endings) {
    expect(await colourFile({ ...file, path: `src/a.${ending}` }, signal), ending).toBeDefined();
  }
});
