#!/usr/bin/env bun
// Writes the schemas this package holds a server's answers to, from the bundles each tool commits:
// the documents its routes answer, with their words for people left out. `--check` fails where a
// written one is not what its bundle gives.
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { isRecord } from "../src/shared/check.ts";

const ROOT = new URL("../../../../", import.meta.url);
const BUNDLES = [
  {
    bundle: "tests/fixtures/document_schemas/bundle.json",
    written: "llmlint-ui/packages/ui/src/generated/llmlint.ts",
    documents: /^history-(?!refresh)/,
  },
  {
    bundle: "llmlint-test/schemas/documents/bundle.json",
    written: "llmlint-ui/packages/ui/src/generated/llmlint-test.ts",
    documents: /^test-(?!discovery|refresh)/,
  },
];

/** The keywords src/shared/check.ts reads. */
const READ = new Set(
  "$ref type const enum pattern minimum required properties patternProperties items anyOf oneOf x-llmlint-schema".split(
    " ",
  ),
);
/** What says something to a person, or nothing a reader is held to. */
const LEFT_OUT = new Set("$schema title description format default examples additionalProperties".split(" "));

/** `schema` in the keywords a check reads; one it does not know stops the build rather than go unchecked. */
function bare(schema: unknown): unknown {
  if (Array.isArray(schema)) return schema.map(bare);
  // The schema of anything at all.
  if (schema === true) return {};
  if (!isRecord(schema)) return schema;
  const kept = Object.entries(schema).filter(([keyword]) => !LEFT_OUT.has(keyword));
  const unknown = kept.find(([keyword]) => !READ.has(keyword));
  if (unknown) throw new Error(`src/shared/check.ts reads no \`${unknown[0]}\`; teach it that keyword, then rerun`);
  return Object.fromEntries(
    kept.map(([keyword, value]) => [
      keyword,
      (keyword === "properties" || keyword === "patternProperties") && isRecord(value)
        ? each(value, bare)
        : bare(value),
    ]),
  );
}

const each = (schemas: Record<string, unknown>, change: (schema: unknown) => unknown) =>
  Object.fromEntries(Object.entries(schemas).map(([name, schema]) => [name, change(schema)]));

/** The definitions `schema` refers to, through one another. */
function referred(schema: unknown, $defs: Record<string, unknown>, found = new Set<string>()): Set<string> {
  for (const [, name = ""] of JSON.stringify(schema).matchAll(/"#\/\$defs\/([^"]+)"/g)) {
    if (found.has(name)) continue;
    found.add(name);
    referred($defs[name], $defs, found);
  }
  return found;
}

/** Does `does`, or stops with what went wrong in the system's words and what to do about it. */
function orStop<T>(does: () => T, what: string, next: string): T {
  try {
    return does();
  } catch (error) {
    console.error(`generate: ${what}: ${error instanceof Error ? error.message : String(error)}; ${next}`);
    process.exit(1);
  }
}

function written(bundle: string, documents: RegExp): string {
  const read: unknown = JSON.parse(readFileSync(new URL(bundle, ROOT), "utf8"));
  if (!isRecord(read) || !isRecord(read.properties) || !isRecord(read.$defs)) {
    throw new Error(`${bundle} holds no \`properties\` and \`$defs\``);
  }
  const $defs = each(read.$defs, bare);
  // An address of another kind is shown as text and never linked (ExternalLink), which is no reason
  // to refuse every row beside it.
  $defs.Url = { type: "string" };
  const properties = Object.fromEntries(
    Object.entries(each(read.properties, bare)).filter(([name]) => documents.test(name)),
  );
  const used = referred(properties, $defs);
  const kept = Object.fromEntries(Object.entries($defs).filter(([name]) => used.has(name)));
  return `// Written by scripts/generate.ts from ${bundle}. Do not edit.
import type { SchemaBundle } from "../shared/check.ts";

export const SCHEMAS: SchemaBundle = ${JSON.stringify({ properties, $defs: kept }, null, 1)};
`;
}

const check = process.argv[2] === "--check";
if (process.argv.length > (check ? 3 : 2)) {
  console.error("generate: give nothing, or --check");
  process.exit(2);
}
for (const { bundle, written: path, documents } of BUNDLES) {
  const rerun = "run bun llmlint-ui/packages/ui/scripts/generate.ts";
  const text = orStop(
    () => written(bundle, documents),
    `cannot generate from ${bundle}`,
    `if that file is damaged, restore it with git checkout -- ${bundle}, then ${rerun}`,
  );
  const file = fileURLToPath(new URL(path, ROOT));
  if (!check) {
    orStop(() => writeFileSync(file, text), `cannot write ${path}`, `make it writable, then ${rerun}`);
  } else if (orStop(() => readFileSync(file, "utf8"), `cannot read ${path}`, rerun) !== text) {
    console.error(`generate: ${path} is not what ${bundle} gives; ${rerun}`);
    process.exit(1);
  }
}
