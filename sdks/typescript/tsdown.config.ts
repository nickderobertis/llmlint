import { defineConfig } from "tsdown";

export default defineConfig({
  clean: true,
  dts: true,
  entry: ["src/index.ts", "src/types.ts"],
  format: ["esm"],
  fixedExtension: true,
  platform: "node",
  target: "node18",
});
