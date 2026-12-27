import { fileURLToPath } from "node:url";
import { generate } from "@llmlint/typescript-tools";

const at = (path: string) => fileURLToPath(new URL(path, import.meta.url));

process.exitCode = await generate(
  {
    bundle: at("../../documents.json"),
    types: at("../src/generated/documents.ts"),
    client: {
      schemas: at("../src/generated/schemas.ts"),
      program: at("../src/generated/program.ts"),
      settings: at("../src/generated/settings.ts"),
    },
    regenerate: "bun llmlint-test/sdks/typescript/scripts/generate.ts",
  },
  process.argv.slice(2),
);
