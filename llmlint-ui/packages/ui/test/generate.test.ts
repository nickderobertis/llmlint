// The generator run as a person runs it, over a copy of the files it reads and writes.
import { afterEach, beforeEach, expect, test } from "bun:test";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const REPOSITORY = fileURLToPath(new URL("../../../../", import.meta.url));
const SCRIPT = "llmlint-ui/packages/ui/scripts/generate.ts";
const BUNDLE = "tests/fixtures/document_schemas/bundle.json";
const WRITTEN = "llmlint-ui/packages/ui/src/generated/llmlint.ts";
const FILES = [
  SCRIPT,
  BUNDLE,
  WRITTEN,
  "llmlint-ui/packages/ui/src/shared/check.ts",
  "llmlint-ui/packages/ui/src/generated/llmlint-test.ts",
  "llmlint-test/schemas/documents/bundle.json",
];

let root = "";
beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "llmlint-ui-generate-"));
  for (const file of FILES) cpSync(join(REPOSITORY, file), join(root, file));
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

function generate(...given: string[]) {
  // Nx forces colour, which bun gives what a script writes as an error.
  const env = { ...process.env, FORCE_COLOR: undefined, NO_COLOR: "1" };
  const { exitCode, stderr } = Bun.spawnSync([process.execPath, join(root, SCRIPT), ...given], { env });
  return { exitCode, said: stderr.toString().trim() };
}

test("what is committed is current, and one that is stale is named and written again", () => {
  expect(generate("--check")).toEqual({ exitCode: 0, said: "" });
  const current = readFileSync(join(root, WRITTEN), "utf8");
  writeFileSync(join(root, WRITTEN), "stale");
  const stale = generate("--check");
  expect(stale.exitCode).toBe(1);
  expect(stale.said).toBe(`generate: ${WRITTEN} is not what ${BUNDLE} gives; run bun ${SCRIPT}`);
  expect(generate()).toEqual({ exitCode: 0, said: "" });
  expect(readFileSync(join(root, WRITTEN), "utf8")).toBe(current);
});

test("a file that is lost, damaged or cannot be written is named in one line, with what to do", () => {
  rmSync(join(root, WRITTEN));
  const unread = generate("--check");
  expect(unread.exitCode).toBe(1);
  expect(unread.said).toMatch(/^generate: cannot read .*generated\/llmlint\.ts: ENOENT.*; run bun .*generate\.ts$/);
  mkdirSync(join(root, WRITTEN));
  const unwritten = generate();
  expect(unwritten.exitCode).toBe(1);
  // Windows says EEXIST of a directory standing where the file goes.
  expect(unwritten.said).toMatch(/^generate: cannot write .*: (EISDIR|EEXIST).*; make it writable, then run bun .*$/);
  for (const damage of ["{", "{}"]) {
    writeFileSync(join(root, BUNDLE), damage);
    const damaged = generate("--check");
    expect(damaged.exitCode).toBe(1);
    expect(damaged.said).toMatch(/^generate: cannot generate from .*bundle\.json: .*git checkout -- .*bundle\.json.*$/);
  }
});
