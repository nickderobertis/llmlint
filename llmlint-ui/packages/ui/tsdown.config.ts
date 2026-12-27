import { readFileSync } from "node:fs";
import { defineConfig } from "tsdown";
import { isRecord } from "./src/shared/check.ts";

const manifest: unknown = JSON.parse(readFileSync(new URL("package.json", import.meta.url), "utf8"));
if (!isRecord(manifest) || !isRecord(manifest.exports)) throw new Error("package.json has no map of `exports`");
/** The entry points package.json exports: those that name a module, not a file as it is. */
const entries = Object.entries(manifest.exports).flatMap(([path, target]) =>
  isRecord(target) ? [path.replace("./", "")] : [],
);

export default defineConfig({
  clean: true,
  copy: [{ from: "src/styles.css", to: "dist" }],
  // Nobody using this package has the SDKs its types come from, so they are written into its own.
  deps: { dts: { alwaysBundle: ["@llmlint/sdk/types", "@llmlint/test-sdk/types"] } },
  dts: true,
  // Each entry point can be imported alone; what two share is split into common chunks.
  entry: Object.fromEntries(entries.map((name) => [name, `src/${name}/index.ts`])),
  format: ["esm"],
  fixedExtension: true,
  platform: "browser",
  sourcemap: true,
});
