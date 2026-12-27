import { afterEach, beforeEach, expect, setDefaultTimeout, test } from "bun:test";
import { chmodSync, cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { pathToFileURL } from "node:url";
import { asking, ProgramError, type Question } from "../src/program.ts";
import type { Location, Settings } from "../src/settings.ts";

// Each test starts programs, which can take over Bun's 5 s default on a macOS runner.
setDefaultTimeout(60_000);

const STAND_IN = join(import.meta.dir, "stand-in.ts");

class StandInError extends ProgramError {}

interface Options extends Settings {
  readonly tag?: string | readonly string[];
  readonly limit?: number;
  readonly yes?: boolean;
}

const LIST: Question<Options> = {
  command: [STAND_IN, "notes"],
  document: "asked",
  options: { cwd: true, dir: true, discovery: true, refresh: true, tag: true, limit: true, yes: true },
};
const schemas = {
  properties: { asked: { $ref: "#/$defs/Asked" } },
  $defs: {
    Asked: {
      type: "object",
      properties: { asked: { type: "array", items: { type: "string" } }, count: { type: "integer", format: "uint32" } },
      required: ["asked"],
    },
  },
};

let folder: string;
let ask: ReturnType<typeof asking>;
const { PATH } = process.env;
/** What an SDK installed in `where` asks with. */
const askingFrom = (where: string) =>
  asking({
    name: "stand-in",
    variable: "STAND_IN_BIN",
    package: "@made-up/stand-in",
    beside: pathToFileURL(join(where, "sdk.mjs")).href,
    schemas,
    refusal: StandInError,
  });
beforeEach(() => {
  folder = mkdtempSync(join(tmpdir(), "llmlint-program-"));
  ask = askingFrom(folder);
});
afterEach(() => {
  rmSync(folder, { recursive: true, force: true });
  delete process.env.STAND_IN_SAYS;
  delete process.env.STAND_IN_BIN;
  process.env.PATH = PATH;
});

const program = process.execPath;
const refusal = (options: Location = { program }) =>
  ask(LIST, options).then(
    (answer) => expect.unreachable(`it answered ${JSON.stringify(answer)}`),
    (error: unknown) => {
      if (error instanceof StandInError) return error;
      throw error;
    },
  );

test("each option is one argument with its value, and what is left out is none", async () => {
  const plugin = { name: "other", command: ["/srv/example/plugin", "--as", "it is"] };
  const options = {
    program,
    cwd: "/srv/example",
    dir: undefined,
    discovery: [plugin],
    refresh: true,
    tag: ["a", "--yes"],
    limit: 0,
    yes: false,
  };
  expect(await ask<object>(LIST, options, ["-x", 3])).toEqual({
    asked: [
      "notes",
      "--cwd=/srv/example",
      `--discovery=${JSON.stringify(plugin)}`,
      "--refresh",
      "--tag=a",
      "--tag=--yes",
      "--limit=0",
      "--format=json",
      "--",
      "-x",
      "3",
    ],
  });
  const none: Options = { program, discovery: [], tag: [] };
  expect(await ask<object>(LIST, none)).toEqual({ asked: ["notes", "--no-discovery", "--format=json"] });
  // As a caller without types can ask.
  const misspelled = { program, tags: "a" };
  await expect(ask(LIST, misspelled)).rejects.toThrow(new TypeError("no option is named tags"));
  const unset = { program, tags: undefined };
  await expect(ask(LIST, unset)).rejects.toThrow(new TypeError("no option is named tags"));
});

test("a refusal is the program's own words and code, and what is no refusal has no code", async () => {
  process.env.STAND_IN_SAYS = "refusal";
  const refused = await refusal();
  expect(refused).toBeInstanceOf(StandInError);
  expect(refused).toMatchObject({
    name: "StandInError",
    message: "standin: error: there is no such note",
    exitCode: 2,
  });
  process.env.STAND_IN_SAYS = "nothing";
  expect(await refusal()).toMatchObject({ message: "stand-in ended with exit code 3", exitCode: 3 });
  if (process.platform !== "win32") {
    process.env.STAND_IN_SAYS = "signal";
    expect(await refusal()).toMatchObject({ message: "stand-in ended with SIGKILL", exitCode: null });
  }
  const absent = await refusal({ program: join(folder, "absent") });
  expect(absent).toMatchObject({ exitCode: null, cause: { code: "ENOENT" } });
  expect(absent.message).toContain("install @made-up/stand-in, or name the program with `program` or STAND_IN_BIN");
});

test("an answer outside its schema is refused, and one with more than it knows is not", async () => {
  for (const [said, why] of [
    ["no JSON", "printed no asked document: SyntaxError"],
    ['{"count": 1}', "must have required property 'asked'"],
    ['{"asked": [1]}', "it/asked/0 must be string"],
    ['{"asked": [], "count": 1.5}', "it/count must be integer"],
  ] as const) {
    process.env.STAND_IN_SAYS = said;
    const refused = await refusal();
    expect(refused.exitCode).toBeNull();
    expect(refused.message).toContain(why);
  }
  process.env.STAND_IN_SAYS = '{"asked": [], "later": true}';
  expect(await ask<object>(LIST, { program })).toEqual({ asked: [], later: true });
});

test("the program is the one named, the variable's, the package's beside the SDK, then PATH's", async () => {
  // Each answers with a word of its own; the program named runs the stand-in, which says its command.
  const installed = join(folder, "node_modules/@made-up/stand-in");
  const script = (name: string) => `console.log(JSON.stringify({ asked: [${JSON.stringify(name)}] }));\n`;
  mkdirSync(installed, { recursive: true });
  writeFileSync(join(installed, "launch.js"), script("package"));
  writeFileSync(join(installed, "package.json"), JSON.stringify({ bin: { "stand-in": "launch.js" } }));
  const answered = async (options?: Location) => (await ask<{ asked: string[] }>(LIST, options)).asked[0];

  expect(await answered({ program })).toBe("notes");
  process.env.STAND_IN_BIN = join(folder, "absent");
  expect(await answered({ program })).toBe("notes");
  expect((await refusal({})).message).toContain("absent");
  process.env.STAND_IN_BIN = program;
  expect(await answered()).toBe("notes");
  process.env.STAND_IN_BIN = "";
  expect(await answered()).toBe("package");

  writeFileSync(join(installed, "package.json"), "{}");
  expect((await refusal({})).message).toContain("has no command named stand-in");
  const bin = join(folder, "bin");
  ask = askingFrom(tmpdir());
  mkdirSync(bin);
  process.env.PATH = [bin, PATH].join(delimiter);
  expect((await refusal({})).message).toContain("could not run stand-in");
  if (process.platform === "win32") {
    // As npm installs a command globally there: a shim only a shell starts, beside its package.
    writeFileSync(join(bin, "stand-in.cmd"), "@exit 9\r\n");
    const global = join(bin, "node_modules/@made-up/stand-in");
    mkdirSync(global, { recursive: true });
    writeFileSync(join(global, "launch.js"), script("global"));
    writeFileSync(join(global, "package.json"), JSON.stringify({ bin: { "stand-in": "launch.js" } }));
    expect(await answered()).toBe("global");
    cpSync(program, join(bin, "stand-in.exe"));
  } else {
    writeFileSync(join(bin, "stand-in"), `#!${program}\n${script("path")}`);
    chmodSync(join(bin, "stand-in"), 0o755);
  }
  expect(await answered()).toBe(process.platform === "win32" ? "notes" : "path");
});
