import { afterEach, beforeEach, expect, setDefaultTimeout, spyOn, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { compileTypes, exampleTypeErrors, exampleTypeErrorsIn, generate } from "../src/index.ts";

// Each test runs the TypeScript compiler, which takes over Bun's 5 s default on a macOS runner.
setDefaultTimeout(60_000);

const BUNDLE = {
  title: "Documents",
  type: "object",
  properties: { note: { $ref: "#/$defs/Note" }, wish: { $ref: "#/$defs/Wish" }, tags: { $ref: "#/$defs/Tags" } },
  required: ["note", "wish", "tags"],
  $defs: {
    Tag: { type: "string", description: "A tag.", pattern: "^t" },
    Tags: { type: "object", additionalProperties: false, patternProperties: { "^k": { $ref: "#/$defs/Tag" } } },
    Author: { type: "object", properties: { name: { type: "string" } }, required: ["name"] },
    Note: {
      type: "object",
      properties: {
        author: { $ref: "#/$defs/Author", description: "Who wrote it." },
        text: { type: ["string", "null"] },
      },
      required: ["author", "text"],
    },
    Wish: {
      type: "object",
      properties: { id: { type: "integer" } },
      required: ["id"],
      oneOf: [
        {
          type: "object",
          properties: { kind: { const: "big" }, size: { type: "integer" } },
          required: ["kind", "size"],
        },
        { type: "object", properties: { kind: { const: "small" } }, required: ["kind"] },
      ],
    },
  },
};

let directory: string;
let types: string;
beforeEach(async () => {
  directory = mkdtempSync(join(tmpdir(), "llmlint-types-"));
  types = join(directory, "documents.ts");
  writeFileSync(types, await compileTypes(JSON.stringify(BUNDLE)));
});
afterEach(() => rmSync(directory, { recursive: true, force: true }));

test("each shape is declared once, under its own name", () => {
  const declared = [...readFileSync(types, "utf8").matchAll(/^export (?:interface|type) (\w+)/gm)].map(
    ([, name]) => name,
  );
  expect(declared.sort()).toEqual(["Author", "Documents", "Note", "Tag", "Tags", "Wish"]);
});

test("members whose keys are held to a pattern are typed by their value", () => {
  const errors = (text: string) => exampleTypeErrors(types, new Map([["tags", text]]));
  expect(errors('{"key": "tag"}')).toEqual([]);
  expect(errors('{"key": 1}')).toEqual(["tags: Type 'number' is not assignable to type 'string'."]);
  expect(readFileSync(types, "utf8")).toContain("/**\n * A tag.\n */\nexport type Tag = string;");
});

test("examples are held to every member, a union's shared ones included", () => {
  const errors = (name: string, text: string) => exampleTypeErrors(types, new Map([[name, text]]));
  expect(errors("note", '{"author": {"name": "a"}, "text": null}')).toEqual([]);
  expect(errors("wish.small", '{"id": 1, "kind": "small"}')).toEqual([]);
  expect(errors("note.short", '{"author": {"name": "a"}}')[0]).toStartWith("note.short: Property 'text' is missing");
  expect(errors("wish", '{"kind": "small"}')[0]).toContain("'id'");
  expect(errors("nothing", "{}")[0]).toContain("'nothing'");
});

test("an example that is TypeScript but not JSON is refused by name", () => {
  for (const text of ["null!", "{} as any", '{"id": 1, "kind": "small",}']) {
    expect(() => exampleTypeErrors(types, new Map([["wish.odd", text]]))).toThrow("wish.odd: not JSON");
  }
});

test("a directory's examples are all read, and an empty one is refused", () => {
  expect(() => exampleTypeErrorsIn(types, directory)).toThrow("no example documents");
  writeFileSync(join(directory, "note.json"), '{"author": {"name": 1}, "text": "t"}');
  writeFileSync(join(directory, "wish.json"), '{"id": 1, "kind": "big", "size": 2}');
  expect(exampleTypeErrorsIn(types, directory)).toEqual(["note: Type 'number' is not assignable to type 'string'."]);
});

test("--check passes on what was written and fails, naming the fix, once either side changes", async () => {
  const bundle = join(directory, "bundle.json");
  const at = (name: string) => join(directory, `${name}.ts`);
  const client = { schemas: at("schemas"), program: at("program"), settings: at("settings") };
  const files = { bundle, types, client, regenerate: "the generator" };
  const said = spyOn(console, "error").mockImplementation(() => {});
  try {
    writeFileSync(bundle, JSON.stringify(BUNDLE));
    expect(await generate(files, [])).toBe(0);
    expect((await import(client.schemas)).SCHEMAS).toEqual(BUNDLE);
    expect(await generate(files, ["--check"])).toBe(0);
    expect(said).not.toHaveBeenCalled();

    const written = readFileSync(types, "utf8");
    writeFileSync(types, written.replace("text:", "words:"));
    expect(await generate(files, ["--check"])).toBe(1);
    expect(said.mock.lastCall?.[0]).toContain("run the generator and commit it");

    writeFileSync(types, written);
    for (const path of Object.values(client)) {
      const text = readFileSync(path, "utf8");
      writeFileSync(path, `${text}// By hand.\n`);
      expect(await generate(files, ["--check"])).toBe(1);
      expect(said.mock.lastCall?.[0]).toContain(path);
      writeFileSync(path, text);
    }
    writeFileSync(bundle, JSON.stringify(BUNDLE).replaceAll('"text"', '"words"'));
    expect(await generate(files, ["--check"])).toBe(1);

    expect(await generate(files, ["--chek"])).toBe(2);
    expect(readFileSync(types, "utf8")).toBe(written);
  } finally {
    said.mockRestore();
  }
});

test("a bundle or types file that cannot be used is named, with what to do", async () => {
  const bundle = join(directory, "bundle.json");
  const files = { bundle, types: join(directory, "absent", "documents.ts"), regenerate: "the generator" };
  const said = spyOn(console, "error").mockImplementation(() => {});
  try {
    expect(await generate(files, [])).toBe(1);
    expect(said.mock.lastCall?.[0]).toContain("bundle.json: ENOENT");
    writeFileSync(bundle, "{");
    expect(await generate(files, [])).toBe(1);
    expect(said.mock.lastCall?.[0]).toContain("restore it from git");
    writeFileSync(bundle, JSON.stringify(BUNDLE));
    for (const args of [[], ["--check"]]) {
      expect(await generate(files, args)).toBe(1);
      expect(said.mock.lastCall?.[0]).toContain("then run the generator");
    }
  } finally {
    said.mockRestore();
  }
});

test("a schema that is no bundle is refused", () => {
  expect(compileTypes('{"title": "RuleSet"}')).rejects.toThrow("not a schema bundle");
});
