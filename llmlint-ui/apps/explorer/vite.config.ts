import { fileURLToPath } from "node:url";
import tailwind from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const at = (path: string) => fileURLToPath(new URL(path, import.meta.url));

// The API of a running llmlint-ui, for `vite` alone: the built page is served by it.
const api = process.env.LLMLINT_UI_API ?? "http://127.0.0.1:8474";

export default defineConfig({
  root: at("."),
  plugins: [react(), tailwind()],
  // Where llmlint-ui/build.rs looks for it.
  build: { outDir: at("../../page/dist"), emptyOutDir: true, chunkSizeWarningLimit: 2_000 },
  server: { proxy: { "/api": { target: api, changeOrigin: true } } },
});
