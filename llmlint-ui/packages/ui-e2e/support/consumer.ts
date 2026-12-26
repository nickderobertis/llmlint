// The packed consumers every journey here drives: @llmlint/ui as `bun pm pack` packs it, installed
// into fresh projects of their own, outside this repository, whose own node_modules would otherwise
// answer for a package the consumer lacks. `pages` has the optional peer and holds the browser pages
// (consumer/*.html), built by Vite as a consumer's own build would; `bare` has React alone.
import { execFile, execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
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

function versionOf(name: string): string {
  const manifest: unknown = createRequire(join(PROJECT, "package.json"))(`${name}/package.json`);
  if (typeof manifest === "object" && manifest && "version" in manifest && typeof manifest.version === "string") {
    return manifest.version;
  }
  throw new Error(`${name}'s package.json names no version; run \`bun install\`, then rerun`);
}

function install(directory: string, tarball: string, others: readonly string[]): void {
  mkdirSync(directory, { recursive: true });
  const react = versionOf("react");
  const dependencies = {
    "@llmlint/ui": `file:${tarball}`,
    react,
    "react-dom": react,
    ...Object.fromEntries(others.map((name) => [name, versionOf(name)])),
  };
  const manifest = { name: "llmlint-ui-consumer", private: true, type: "module", dependencies };
  writeFileSync(join(directory, "package.json"), JSON.stringify(manifest, null, 2));
  // The workspace's own install left these packages in bun's cache; asking the registry again has
  // been seen to wait for ever on a connection that stalled.
  run(bun, ["install", "--silent", "--prefer-offline"], directory);
}

/** Pack the built package, install it into fresh consumers and build their pages. */
export async function buildConsumer(): Promise<void> {
  if (!existsSync(join(PACKAGE, "dist", "explorer.mjs"))) {
    throw new Error("packages/ui has no build: run `bash scripts/nx run ui:build`, then rerun");
  }
  run(bun, ["pm", "pack", "--destination", WORK, "--quiet"], PACKAGE);
  const tarball = readdirSync(WORK).find((name) => name.endsWith(".tgz"));
  if (!tarball) throw new Error(`bun pm pack wrote no tarball into ${WORK}`);
  install(BARE, join(WORK, tarball), ["@types/react", "@types/react-dom"]);
  install(PAGES, join(WORK, tarball), ["@oneharness/ui"]);
  cpSync(join(PROJECT, "consumer"), PAGES, { recursive: true });
  // Its stylesheet is Tailwind's own source and names folders of its own repository to scan, which
  // Tailwind refuses where they are missing. What to scan here is the installed package.
  const styles = readFileSync(join(PAGES, "node_modules/@oneharness/ui/dist/styles.css"), "utf8");
  writeFileSync(
    join(PAGES, "src", "oneharness.css"),
    `${styles.replace(/ source\("[^"]*"\)/g, "")}
@source "../node_modules/@oneharness/ui/dist";
`,
  );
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
