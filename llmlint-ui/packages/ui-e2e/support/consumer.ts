// The packed consumers every journey here drives: @llmlint/ui as `bun pm pack` packs it, installed
// into fresh projects of their own, outside this repository, whose own node_modules would otherwise
// answer for a package the consumer lacks. `pages` has the optional peer and holds the browser pages
// (consumer/*.html), built by Vite as a consumer's own build would; `bare` has React alone.
import { execFile, execFileSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, extname, join } from "node:path";
import { fileURLToPath } from "node:url";

const PROJECT = fileURLToPath(new URL("..", import.meta.url));
/** The package under test. */
export const PACKAGE = join(PROJECT, "..", "ui");
/** Where global setup builds them, which it tells the journeys' own processes. */
const WORK_VARIABLE = "LLMLINT_UI_E2E_CONSUMERS";
const PREFIX = join(tmpdir(), "llmlint-ui-e2e-");
process.env[WORK_VARIABLE] ??= mkdtempSync(PREFIX);
const WORK = process.env[WORK_VARIABLE];
// It is removed whole at the end, so only a directory made here is taken.
if (!/^[A-Za-z0-9]+$/.test(WORK.startsWith(PREFIX) ? WORK.slice(PREFIX.length) : "")) {
  throw new Error(`${WORK_VARIABLE} is set by the run itself; unset it, then rerun`);
}
/** The consumer with every peer, and its built pages. */
export const PAGES = join(WORK, "pages");
const DIST = join(PAGES, "dist");
/** The consumer with React alone. */
export const BARE = join(WORK, "bare");

const bun = process.platform === "win32" ? "bun.exe" : "bun";

/** What `command` prints, or its own words in an error where it fails. */
export function run(command: string, args: readonly string[], cwd: string): string {
  try {
    return execFileSync(command, args, { cwd, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 90_000 });
  } catch (error) {
    // What execFileSync throws carries these beside the message.
    const { code, stderr = "", stdout = "" } = error as { code?: string; stderr?: string; stdout?: string };
    const how = code === "ETIMEDOUT" ? "did not end within 90 s" : "failed";
    throw new Error(
      `${command} ${args.join(" ")} ${how} in ${cwd}; fix what it names, then rerun:\n${stderr}${stdout}`,
    );
  }
}

/** The same, with this process free to answer it meanwhile. */
export function runAside(command: string, args: readonly string[], cwd: string): Promise<string> {
  return new Promise((done, failed) => {
    execFile(command, args, { cwd, encoding: "utf8", maxBuffer: 64 << 20 }, (error, stdout, stderr) =>
      error ? failed(new Error(`${command} ${args.join(" ")} failed in ${cwd}:\n${stderr}`)) : done(stdout),
    );
  });
}

/** Where `name` is installed for whoever imports it from `from`. */
function installed(name: string, from: string): string {
  const paths = createRequire(join(from, "package.json")).resolve.paths(name) ?? [];
  const found = paths.map((path) => join(path, name)).find((path) => existsSync(join(path, "package.json")));
  if (!found) throw new Error(`${name} is not installed; run \`bun install\`, then rerun`);
  return realpathSync(found);
}

const isMap = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** What a package's manifest maps under `field`, which is nothing where it has no such field. */
function mapIn(directory: string, field: "dependencies" | "peerDependencies" | "exports"): Record<string, unknown> {
  const path = join(directory, "package.json");
  const manifest: unknown = JSON.parse(readFileSync(path, "utf8"));
  const map = isMap(manifest) ? (manifest[field] ?? {}) : undefined;
  if (!isMap(map)) throw new Error(`${path} holds no map under \`${field}\``);
  return map;
}

const named = (directory: string, field: "dependencies" | "peerDependencies") => Object.keys(mapIn(directory, field));

/** Every entry point the package's manifest exports as a module. */
export const entryPoints = (): string[] =>
  Object.entries(mapIn(PACKAGE, "exports")).flatMap(([path, target]) =>
    isMap(target) ? [path.replace("./", "")] : [],
  );

/**
 * A project holding the packed package, what its manifest depends on, and `others`: exactly what an
 * install would give it. They are linked from the workspace's own install, so nothing here asks a
 * registry; a package the manifest leaves out is missing here as it would be there.
 */
function install(directory: string, tarball: string, others: readonly string[]): void {
  const modules = join(directory, "node_modules");
  const library = join(modules, "@llmlint", "ui");
  mkdirSync(library, { recursive: true });
  run("tar", ["-xzf", tarball, "-C", library, "--strip-components", "1"], directory);
  writeFileSync(
    join(directory, "package.json"),
    JSON.stringify({ name: "llmlint-ui-consumer", private: true, type: "module" }),
  );
  const link = (name: string, from: string) => {
    const at = join(modules, name);
    if (existsSync(at)) return;
    mkdirSync(dirname(at), { recursive: true });
    symlinkSync(installed(name, from), at, "junction");
  };
  for (const name of named(library, "dependencies")) link(name, PACKAGE);
  for (const name of others) link(name, PROJECT);
}

/** Pack the built package, install it into fresh consumers and build their pages. */
export async function buildConsumer(): Promise<void> {
  if (!existsSync(join(PACKAGE, "dist", "explorer.mjs"))) {
    throw new Error("packages/ui has no build: run `bash scripts/nx run ui:build`, then rerun");
  }
  run(bun, ["pm", "pack", "--destination", WORK, "--quiet"], PACKAGE);
  const tarball = readdirSync(WORK).find((name) => name.endsWith(".tgz"));
  if (!tarball) throw new Error(`bun pm pack wrote no tarball into ${WORK}`);
  const own = ["react", "react-dom", "@types/react", "@types/react-dom"];
  install(BARE, join(WORK, tarball), own);
  const harness = installed("@oneharness/ui", PROJECT);
  install(PAGES, join(WORK, tarball), [...own, "@oneharness/ui"]);
  // The optional peer brings peers of its own, which are installed beside it.
  for (const name of named(harness, "peerDependencies")) {
    const at = join(PAGES, "node_modules", name);
    if (existsSync(at)) continue;
    mkdirSync(dirname(at), { recursive: true });
    symlinkSync(installed(name, harness), at, "junction");
  }
  cpSync(join(PROJECT, "consumer"), PAGES, { recursive: true });
  const pages = readdirSync(PAGES).filter((name) => name.endsWith(".html"));
  const { build } = await import("vite");
  const { default: react } = await import("@vitejs/plugin-react");
  const { default: tailwind } = await import("@tailwindcss/vite");
  await build({
    root: PAGES,
    configFile: false,
    logLevel: "error",
    plugins: [react(), tailwind()],
    build: {
      outDir: DIST,
      chunkSizeWarningLimit: 4_000,
      rollupOptions: { input: Object.fromEntries(pages.map((page) => [page, join(PAGES, page)])) },
    },
  });
}

/** Remove what {@link buildConsumer} made. */
export function removeConsumer(): void {
  rmSync(WORK, { recursive: true, force: true });
}

const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
};

/** A built page or asset by its path. */
export function consumerFile(path: string): { body: Buffer; type: string } | undefined {
  if (path.includes("..")) return undefined;
  try {
    return { body: readFileSync(join(DIST, path)), type: TYPES[extname(path)] ?? "application/octet-stream" };
  } catch {
    return undefined;
  }
}
