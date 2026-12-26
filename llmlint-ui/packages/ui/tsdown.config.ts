import { readFileSync } from "node:fs";
import { defineConfig } from "tsdown";

const { exports }: { exports: Record<string, unknown> } = JSON.parse(
  readFileSync(new URL("package.json", import.meta.url), "utf8"),
);
/** The entry points package.json exports: those that name a module, not a file as it is. */
const entries = Object.keys(exports).flatMap((path) =>
  typeof exports[path] === "string" ? [] : [path.replace("./", "")],
);

export default defineConfig({
  clean: true,
  copy: [{ from: "src/styles.css", to: "dist" }],
  // Nobody using this package has the SDKs its types come from, so they are written into its own.
  deps: { dts: { alwaysBundle: ["@llmlint/sdk", "@llmlint/test-sdk"] } },
  dts: true,
  // Each entry point can be imported alone; what two share is split into common chunks.
  entry: Object.fromEntries(entries.map((name) => [name, `src/${name}/index.ts`])),
  format: ["esm"],
  fixedExtension: true,
  platform: "browser",
  sourcemap: true,
});
