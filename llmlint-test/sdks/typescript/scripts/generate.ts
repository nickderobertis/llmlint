import { fileURLToPath } from "node:url";
import { generate } from "@llmlint/typescript-tools";

const at = (path: string) => fileURLToPath(new URL(path, import.meta.url));

process.exitCode = await generate(
  {
    bundle: at("../../../schemas/documents/bundle.json"),
    types: at("../src/generated/documents.ts"),
    regenerate: "bun llmlint-test/sdks/typescript/scripts/generate.ts",
  },
  process.argv.slice(2),
);
