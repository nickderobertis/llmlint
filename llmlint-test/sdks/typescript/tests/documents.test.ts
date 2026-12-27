import { expect, setDefaultTimeout, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { exampleTypeErrors, exampleTypeErrorsIn } from "@llmlint/typescript-tools";

// Each test runs the TypeScript compiler, which takes over Bun's 5 s default on a macOS runner.
setDefaultTimeout(60_000);

const TYPES = resolve(import.meta.dir, "../src/generated/documents.ts");
const EXAMPLES = resolve(import.meta.dir, "../../../tests/fixtures/history_documents");
const example = (name: string) => readFileSync(join(EXAMPLES, `${name}.json`), "utf8");

test("every example document is of its document's type", () => {
  expect(exampleTypeErrorsIn(TYPES, EXAMPLES)).toEqual([]);
});

test("a renamed member, a member of the wrong type and an unknown word are each a type error", () => {
  const altered = {
    "test-suites": example("test-suites").replace('"case_count"', '"cases"'),
    "test-prune": example("test-prune").replace(/"applied": \w+/, '"applied": "yes"'),
    "rule-examples": example("rule-examples").replace('"verdict": "fail"', '"verdict": "bad"'),
    // In llmlint's own document, inside.
    "test-lint": example("test-lint").replace('"outcome": "pass"', '"outcome": "fine"'),
  };
  const errors = exampleTypeErrors(TYPES, new Map(Object.entries(altered)));
  for (const [name, member] of Object.entries({
    "test-suites": '"cases"',
    "test-prune": "'string'",
    "rule-examples": '"bad"',
    "test-lint": '"fine"',
  })) {
    expect(errors.some((error) => error.startsWith(`${name}: `) && error.includes(member))).toBe(true);
  }
});

test("the types entry has nothing to run, so a browser can load it", async () => {
  const built = await Bun.build({ entrypoints: [resolve(import.meta.dir, "../src/types.ts")], target: "browser" });
  expect(built.logs).toEqual([]);
  expect((await built.outputs[0]?.text())?.replace(/\/\/.*|\s/g, "")).toBe("");
});
