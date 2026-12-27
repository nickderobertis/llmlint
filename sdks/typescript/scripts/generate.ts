import { fileURLToPath } from "node:url";
import { generate } from "@llmlint/typescript-tools";

const at = (path: string) => fileURLToPath(new URL(path, import.meta.url));

process.exitCode = await generate(
  {
    bundle: at("../../../tests/fixtures/document_schemas/bundle.json"),
    types: at("../src/generated/documents.ts"),
    client: {
      schemas: at("../src/generated/schemas.ts"),
      program: at("../src/generated/program.ts"),
      settings: at("../src/generated/settings.ts"),
    },
    regenerate: "bun sdks/typescript/scripts/generate.ts",
  },
  process.argv.slice(2),
);
