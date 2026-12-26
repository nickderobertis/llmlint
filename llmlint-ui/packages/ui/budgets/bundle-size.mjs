// The `llmlint-ui-library-gzip-kb` budget's command: the gzipped kilobytes (1,000 bytes) a
// consumer's bundle gains from everything @llmlint/ui exports, bundled from its build (`dist`) as
// one minified production bundle. React and @oneharness/ui are left out, and so are the grammars,
// which load on demand; the highlighter itself and the word diff are counted.
//
// No test covers it: one would make the same bundles to say the same number. What holds the number is
// checked on every run instead: the whole must be larger than each part and hold the highlighter, the
// word diff and the stylesheet, so an entry point dropped from the bundle fails here.
//
// Usage: node budgets/bundle-size.mjs   (from llmlint-ui/packages/ui, after its build)
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";
import { report } from "@onebudgetspec/sdk";

const root = fileURLToPath(new URL("../", import.meta.url));
const GRAMMARS = "highlight.js/lib/languages/";
const LEFT_OUT = ["react", "react/jsx-runtime", "react-dom", "@oneharness/ui"];

/** Every entry point and stylesheet the package exports, read from its manifest so that a new one is measured too. */
function exported() {
  const exports = JSON.parse(readFileSync(join(root, "package.json"), "utf8"))?.exports;
  if (typeof exports !== "object" || exports === null) throw Error("package.json has no map of `exports`");
  const files = Object.entries(exports)
    .filter(([name]) => name !== "./package.json")
    .map(([name, target]) => {
      const file = typeof target === "string" ? target : target?.import;
      if (typeof file !== "string") throw Error(`package.json exports ${name} with no file to import`);
      return { name: name.slice(2), file: join(root, file) };
    });
  const missing = files.find(({ file }) => !existsSync(file));
  if (missing) throw Error(`${missing.file} is not built; run \`bash scripts/nx run ui:build\`, then rerun`);
  return files;
}

/** The gzipped bytes of one production bundle that uses everything in `files`. */
function bundled(files, external = [...LEFT_OUT, `${GRAMMARS}*`], holds = []) {
  // Not in `dist`, which the journeys may be packing at the same time.
  const work = mkdtempSync(join(tmpdir(), "llmlint-ui-size-"));
  try {
    const path = (file) => JSON.stringify(file.replaceAll("\\", "/"));
    const scripts = files.filter(({ file }) => !file.endsWith(".css"));
    const source = [
      ...scripts.map(({ file }, at) => `import * as e${at} from ${path(file)};`),
      ...files.filter(({ file }) => file.endsWith(".css")).map(({ file }) => `import ${path(file)};`),
      // Every export used, so that the bundler keeps all of it.
      `globalThis.kept = [${scripts.map((_, at) => `e${at}`).join(", ")}];`,
    ];
    writeFileSync(join(work, "entry.mjs"), source.join("\n"));
    const flags = [
      "--minify",
      "--production",
      "--target",
      "browser",
      ...external.flatMap((name) => ["--external", name]),
    ];
    execFileSync(
      process.platform === "win32" ? "bun.exe" : "bun",
      ["build", join(work, "entry.mjs"), "--outdir", join(work, "out"), ...flags],
      {
        stdio: "pipe",
      },
    );
    const made = readdirSync(join(work, "out")).map((name) => readFileSync(join(work, "out", name)));
    for (const words of holds)
      if (!made.some((text) => text.includes(words))) throw Error(`the bundle holds no ${words}`);
    return made.reduce((sum, text) => sum + gzipSync(text, { level: 9 }).length, 0);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

/** The largest grammar the package can load, which a reader pays for only when a diff needs it. */
function largestGrammar(files) {
  const names = new Set();
  for (const name of readdirSync(join(root, "dist")).filter((each) => each.endsWith(".mjs"))) {
    for (const [, grammar] of readFileSync(join(root, "dist", name), "utf8").matchAll(
      /import\("highlight\.js\/lib\/languages\/([\w-]+)"\)/g,
    ))
      names.add(grammar);
  }
  if (files.length === 0 || names.size === 0)
    throw Error("the build loads no grammar on demand; check src/diff/colour.ts, then rerun");
  const sizes = [...names].map((name) => ({
    name,
    bytes: bundled([{ name, file: fileURLToPath(import.meta.resolve(`${GRAMMARS}${name}`)) }], []),
  }));
  return sizes.reduce((most, each) => (each.bytes > most.bytes ? each : most));
}

try {
  const files = exported();
  const kb = (bytes) => (bytes / 1000).toFixed(1);
  // highlight.js's class prefix, the word diff's own marks and a token of the stylesheet.
  const all = bundled(files, undefined, ["hljs-", "llmlint-diff-word", "--llmlint-color-page"]);
  const sizes = files.map((each) => ({ name: each.name, bytes: bundled([each]) }));
  if (sizes.some(({ bytes }) => bytes >= all)) throw Error("an entry point alone is larger than everything together");
  const alone = sizes.map(({ name, bytes }) => `${name} ${kb(bytes)} kB`);
  const untested = bundled(files.filter(({ name }) => name !== "tests"));
  const grammar = largestGrammar(files);
  report(
    Math.round(all / 100) / 10,
    `everything with styles ${kb(all)} kB gzipped; alone: ${alone.join(", ")}; everything without tests ${kb(untested)} kB; ` +
      `the largest grammar, left out, ${grammar.name} ${kb(grammar.bytes)} kB`,
  );
} catch (error) {
  console.error(`bundle-size: ${error.stderr?.toString().trim() || error.message}`);
  process.exit(1);
}
