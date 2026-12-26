import { defineConfig } from "tsdown";

export default defineConfig({
  clean: true,
  copy: [{ from: "src/styles.css", to: "dist" }],
  // Nobody using this package has the SDKs its types come from, so they are written into its own.
  deps: { dts: { alwaysBundle: ["@llmlint/sdk", "@llmlint/test-sdk"] } },
  dts: true,
  // Each entry point can be imported alone; what two share is split into common chunks.
  entry: {
    data: "src/data/index.ts",
    rules: "src/rules/index.ts",
    runs: "src/runs/index.ts",
    history: "src/history/index.ts",
    tests: "src/tests/index.ts",
    transcript: "src/transcript/index.ts",
    explorer: "src/explorer/index.ts",
  },
  format: ["esm"],
  fixedExtension: true,
  platform: "browser",
  sourcemap: true,
});
