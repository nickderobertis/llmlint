import type { LanguageFn } from "highlight.js";
import type { DiffLine, FileDiff } from "./parse.ts";
import type { Span } from "./words.ts";

/** What a stretch of code is, in the few kinds that have a colour. */
export type CodeKind = "keyword" | "string" | "title" | "type" | "number" | "comment" | "attr" | "meta";

/** A coloured stretch of a line. */
export interface Token extends Span {
  kind: CodeKind;
}

type Grammar = () => Promise<{ default: LanguageFn }>;

const xml: Grammar = () => import("highlight.js/lib/languages/xml");
const css: Grammar = () => import("highlight.js/lib/languages/css");
const javascript: Grammar = () => import("highlight.js/lib/languages/javascript");
const typescript: Grammar = () => import("highlight.js/lib/languages/typescript");
const markdown: Grammar = () => import("highlight.js/lib/languages/markdown");

/** Each language's grammar and those it embeds, its own first, and the endings of its files. */
const LANGUAGES: readonly { grammars: Record<string, Grammar>; files: string }[] = [
  { grammars: { typescript, xml }, files: "ts tsx mts cts" },
  { grammars: { javascript, xml }, files: "js jsx mjs cjs" },
  { grammars: { xml, css, javascript }, files: "html htm xml svg vue svelte plist" },
  { grammars: { css }, files: "css" },
  { grammars: { markdown, xml }, files: "md mdx markdown" },
  { grammars: { rust: () => import("highlight.js/lib/languages/rust") }, files: "rs" },
  { grammars: { python: () => import("highlight.js/lib/languages/python") }, files: "py pyi" },
  { grammars: { yaml: () => import("highlight.js/lib/languages/yaml") }, files: "yml yaml" },
  { grammars: { json: () => import("highlight.js/lib/languages/json") }, files: "json jsonc json5 webmanifest" },
  { grammars: { ini: () => import("highlight.js/lib/languages/ini") }, files: "toml ini cfg editorconfig" },
  { grammars: { bash: () => import("highlight.js/lib/languages/bash") }, files: "sh bash zsh" },
  { grammars: { powershell: () => import("highlight.js/lib/languages/powershell") }, files: "ps1 psm1" },
  { grammars: { go: () => import("highlight.js/lib/languages/go") }, files: "go" },
  { grammars: { java: () => import("highlight.js/lib/languages/java") }, files: "java" },
  { grammars: { kotlin: () => import("highlight.js/lib/languages/kotlin") }, files: "kt kts" },
  { grammars: { swift: () => import("highlight.js/lib/languages/swift") }, files: "swift" },
  { grammars: { c: () => import("highlight.js/lib/languages/c") }, files: "c h" },
  { grammars: { cpp: () => import("highlight.js/lib/languages/cpp") }, files: "cpp cc cxx hpp hh" },
  { grammars: { csharp: () => import("highlight.js/lib/languages/csharp") }, files: "cs" },
  { grammars: { ruby: () => import("highlight.js/lib/languages/ruby") }, files: "rb gemfile rakefile" },
  { grammars: { php: () => import("highlight.js/lib/languages/php") }, files: "php" },
  { grammars: { sql: () => import("highlight.js/lib/languages/sql") }, files: "sql" },
  { grammars: { graphql: () => import("highlight.js/lib/languages/graphql") }, files: "graphql gql" },
  { grammars: { scss: () => import("highlight.js/lib/languages/scss") }, files: "scss" },
  { grammars: { less: () => import("highlight.js/lib/languages/less") }, files: "less" },
  { grammars: { lua: () => import("highlight.js/lib/languages/lua") }, files: "lua" },
  { grammars: { elixir: () => import("highlight.js/lib/languages/elixir") }, files: "ex exs" },
  { grammars: { scala: () => import("highlight.js/lib/languages/scala") }, files: "scala" },
  { grammars: { dart: () => import("highlight.js/lib/languages/dart") }, files: "dart" },
  { grammars: { dockerfile: () => import("highlight.js/lib/languages/dockerfile") }, files: "dockerfile" },
  { grammars: { makefile: () => import("highlight.js/lib/languages/makefile") }, files: "makefile mk" },
];

const BY_ENDING = new Map(LANGUAGES.flatMap((language) => language.files.split(" ").map((end) => [end, language])));

/** Every ending of a file whose language is known. */
export const languageEndings = () => [...BY_ENDING.keys()];

/** A file longer than this, or a line, would hold the page up, so it stays plain. */
const LONGEST_FILE = 150_000;
const LONGEST_LINE = 2_000;

/** What of a file is not coloured because of its size: the whole of it, or some long lines. */
export function tooLarge(file: FileDiff): "file" | "lines" | undefined {
  if (languageOf(file.path) === undefined) return undefined;
  let size = 0;
  let long = false;
  for (const { lines } of file.hunks) {
    for (const { text } of lines) {
      if (text.length > LONGEST_LINE) long = true;
      else size += text.length + 1;
    }
  }
  if (size > LONGEST_FILE) return "file";
  return long ? "lines" : undefined;
}

function languageOf(path: string) {
  const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  return BY_ENDING.get(name.slice(name.lastIndexOf(".") + 1));
}

const KINDS: Record<string, CodeKind> = {
  keyword: "keyword",
  literal: "keyword",
  "selector-tag": "keyword",
  string: "string",
  regexp: "string",
  link: "string",
  symbol: "string",
  code: "string",
  title: "title",
  section: "title",
  function: "title",
  type: "type",
  class: "type",
  built_in: "type",
  tag: "type",
  name: "type",
  "template-tag": "type",
  "selector-class": "type",
  "selector-id": "type",
  number: "number",
  comment: "comment",
  quote: "comment",
  doctag: "comment",
  attr: "attr",
  attribute: "attr",
  variable: "attr",
  property: "attr",
  "template-variable": "attr",
  meta: "meta",
  bullet: "meta",
};

const ENTITIES: Record<string, string> = { "&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": '"', "&#x27;": "'" };

/** highlight.js's answer, spans of escaped text, as the tokens of each line. */
function tokensOf(html: string): Token[][] {
  const lines: Token[][] = [[]];
  const open: (CodeKind | undefined)[] = [];
  let at = 0;
  for (const [part, scope] of html.matchAll(/<span class="hljs-([\w-]+)[^>]*>|<[^>]+>|[^<]+/g)) {
    if (scope !== undefined) open.push(KINDS[scope] ?? open.at(-1));
    else if (part.startsWith("<")) {
      if (part === "</span>") open.pop();
      // A span of an embedded language, which has no kind of its own.
      else open.push(open.at(-1));
    } else {
      const kind = open.at(-1);
      const text = part.replace(/&(?:amp|lt|gt|quot|#x27);/g, (entity) => ENTITIES[entity] ?? entity);
      text.split("\n").forEach((piece, index) => {
        if (index > 0) {
          lines.push([]);
          at = 0;
        }
        if (kind && piece) lines.at(-1)?.push({ start: at, end: at + piece.length, kind });
        at += piece.length;
      });
    }
  }
  return lines;
}

const breathe = () => new Promise((done) => setTimeout(done, 0));

/**
 * The colours of `file`'s lines by its language, each side coloured as the code it was. Nothing
 * for a language not known, a grammar that does not load, or a file too large to colour quickly.
 */
export async function colourFile(file: FileDiff, signal: AbortSignal): Promise<Map<DiffLine, Token[]> | undefined> {
  const language = languageOf(file.path);
  if (!language || tooLarge(file) === "file") return undefined;
  const [{ default: hljs }, ...loaded] = await Promise.all([
    import("highlight.js/lib/core"),
    ...Object.entries(language.grammars).map(async ([name, load]) => [name, (await load()).default] as const),
  ]);
  for (const [name, grammar] of loaded) if (!hljs.getLanguage(name)) hljs.registerLanguage(name, grammar);
  const [name = ""] = Object.keys(language.grammars);
  const colours = new Map<DiffLine, Token[]>();
  let started = performance.now();
  for (const hunk of file.hunks) {
    for (const side of ["removed", "added"] as const) {
      const lines = hunk.lines.filter((line) => line.kind !== (side === "added" ? "removed" : "added"));
      const code = lines.map((line) => (line.text.length > LONGEST_LINE ? "" : line.text)).join("\n");
      const tokens = tokensOf(hljs.highlight(code, { language: name, ignoreIllegals: true }).value);
      lines.forEach((line, index) => {
        colours.set(line, tokens[index] ?? []);
      });
      if (performance.now() - started > 12) {
        await breathe();
        if (signal.aborted) return undefined;
        started = performance.now();
      }
    }
  }
  return colours;
}
