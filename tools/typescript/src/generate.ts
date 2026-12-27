import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { compile, type JSONSchema } from "json-schema-to-typescript";

/** A tool's schema bundle and the TypeScript generated from it. */
export type Generated = {
  bundle: string;
  types: string;
  /** For a package that asks its tool: where the bundle goes as a module, and the source that runs a program. */
  client?: { schemas: string; program: string; settings: string };
  regenerate: string;
};

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const cause = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** Whether `value` is a bundle as `llmlint schema` and `llmlint-test schema` print one. */
function isBundle(value: unknown): value is JSONSchema {
  return isObject(value) && value.title === "Documents" && isObject(value.properties) && isObject(value.$defs);
}

/**
 * `schema`, saying the same, in the shapes the compiler names well. A `$ref` with words of its
 * own beside it goes into an `allOf`, or it is read as a new type and `Source1` appears beside
 * `Source`. Members beside a `oneOf` go into each of its branches, or the union is split off as a
 * type of its own. Members whose keys are held to a pattern are given by their value alone, which is
 * all TypeScript can say of them: the compiler would note the pattern on the value's own type.
 */
function named(schema: unknown): unknown {
  if (Array.isArray(schema)) return schema.map(named);
  if (!isObject(schema)) return schema;
  const { $ref, ...rest } = schema;
  const inner = Object.fromEntries(Object.entries(rest).map(([key, value]) => [key, named(value)]));
  if ($ref !== undefined) {
    return Object.keys(inner).length === 0 ? { $ref } : { ...inner, allOf: [{ $ref }] };
  }
  const { patternProperties, ...record } = inner;
  if (isObject(patternProperties)) {
    return { ...record, additionalProperties: { anyOf: Object.values(patternProperties) } };
  }
  const { properties, required, oneOf, ...words } = inner;
  if (!isObject(properties) || !Array.isArray(oneOf)) return inner;
  const members = (branch: Record<string, unknown>) => ({
    ...branch,
    properties: { ...properties, ...(isObject(branch.properties) ? branch.properties : {}) },
    required: [required, branch.required].flatMap((names) => (Array.isArray(names) ? names : [])),
  });
  return { ...words, oneOf: oneOf.map((branch) => (isObject(branch) ? members(branch) : branch)) };
}

/** The TypeScript of every document in `bundle`, the text of a schema bundle. */
export async function compileTypes(bundle: string): Promise<string> {
  const schema = named(JSON.parse(bundle));
  if (!isBundle(schema)) {
    throw new Error("not a schema bundle: expected the title Documents, properties and $defs");
  }
  return compile(schema, "Documents", {
    additionalProperties: false,
    bannerComment: "/* Generated from the tool's schema bundle. Do not edit. */",
    // Unformatted output would vary with nothing pinned to hold it.
    format: true,
  });
}

/** Each file of `files`, and what it is to hold. */
async function written(files: Generated): Promise<[path: string, text: string][]> {
  const bundle = readFileSync(files.bundle, "utf8");
  const types: [string, string] = [files.types, await compileTypes(bundle)];
  if (!files.client) return [types];
  const note = (from: string) => `/* Generated from ${from}. Do not edit. */\n`;
  const copied = (name: "program" | "settings", path: string): [string, string] => {
    const source = readFileSync(fileURLToPath(new URL(`${name}.ts`, import.meta.url)), "utf8");
    return [path, note(`tools/typescript/src/${name}.ts`) + source];
  };
  return [
    types,
    [
      files.client.schemas,
      `${note("the tool's schema bundle")}export const SCHEMAS: object = ${JSON.stringify(JSON.parse(bundle), null, 1)};\n`,
    ],
    copied("program", files.client.program),
    copied("settings", files.client.settings),
  ];
}

/**
 * Write a tool's generated files, or with `--check` fail where a committed one is not what would be
 * written. Returns the process exit code: 0 done, 1 drifted, 2 a usage error.
 */
export async function generate(files: Generated, args: readonly string[]): Promise<number> {
  const check = args.length === 1 && args[0] === "--check";
  if (args.length > 0 && !check) {
    console.error(`generate: unexpected arguments ${args.join(" ")}; give none, or --check`);
    return 2;
  }
  let generated: [string, string][];
  try {
    generated = await written(files);
  } catch (error) {
    console.error(
      `generate: ${files.bundle}: ${cause(error)}; restore it from git, or regenerate it from the Rust types`,
    );
    return 1;
  }
  let status = 0;
  for (const [path, text] of generated) {
    try {
      if (!check) {
        writeFileSync(path, text);
      } else if (readFileSync(path, "utf8") !== text) {
        console.error(`generate: ${path} is not what ${files.bundle} generates; run ${files.regenerate} and commit it`);
        status = 1;
      }
    } catch (error) {
      console.error(`generate: ${path}: ${cause(error)}; make it readable and writable, then run ${files.regenerate}`);
      return 1;
    }
  }
  return status;
}
