import { expect, setDefaultTimeout, test } from "bun:test";
import { join } from "node:path";
import {
  type Answer,
  type Asked,
  type Asker,
  type Case,
  commandLine,
  disagreements,
  run,
  sdk,
  surface,
  unasked,
} from "../src/conformance.ts";

// Each test starts programs, which can take over Bun's 5 s default on a macOS runner.
setDefaultTimeout(60_000);

const STAND_IN = join(import.meta.dir, "stand-in.ts");
const DRIVER = join(import.meta.dir, "../src/driver.ts");
const COMMANDS = { notes_list: [STAND_IN, "notes", "list"], notes_one: [STAND_IN, "notes", "one"] };
const PROGRAM = process.execPath;

/** Why `answer` was refused. Bun's own `rejects` blocks as it waits, and a program's answer never arrives on Windows. */
const why = (answer: Promise<unknown>) =>
  answer.then(
    (given) => expect.unreachable(`it gave ${JSON.stringify(given)}`),
    (error: Error & { code?: string }) => error,
  );

const list = (options: Asked["options"]): Asked => ({ function: "notes_list", operands: [], options });
const one: Asked = { function: "notes_one", operands: ["a", 0], options: {} };

test("a program's surface is what its help lists, and not what its words mention", async () => {
  expect(await surface(PROGRAM, [STAND_IN, "notes"])).toEqual({ commands: ["list", "one"], flags: [], operands: 0 });
  expect(await surface(PROGRAM, COMMANDS.notes_list)).toEqual({
    commands: [],
    flags: ["tag", "discovered-by", "verbose"],
    operands: 0,
  });
  expect((await surface(PROGRAM, COMMANDS.notes_one)).operands).toBe(2);
});

test("a command, a flag and an operand no case asks are each named", async () => {
  const every = [list({ tag: ["a"], discovered_by: "local" }), list({ verbose: true }), one];
  const missing = (cases: Asked[], commands: Record<string, string[]> = COMMANDS, apart = {}) =>
    unasked(PROGRAM, commands, [STAND_IN, "notes"], cases, apart);
  expect(await missing(every)).toEqual([]);
  expect(await missing([list({ tag: "a", verbose: false }), one])).toEqual([
    `${STAND_IN} notes list --discovered-by`,
    `${STAND_IN} notes list --verbose`,
  ]);
  expect(await missing([list({ tag: "a" }), one], COMMANDS, { notes_list: ["--discovered-by", "--verbose"] })).toEqual(
    [],
  );
  expect(await missing([...every, { ...one, operands: ["a"] }].filter((each) => each !== one))).toEqual([
    `${STAND_IN} notes one with 2 operands`,
  ]);
  expect(await missing(every, { notes_list: COMMANDS.notes_list })).toEqual([`${STAND_IN} notes one`]);
});

test("the command line is asked as a person types it", async () => {
  const cli = commandLine(PROGRAM, COMMANDS, process.env);
  const options = { tag: ["a", "b"], discovery: [{ name: "x" }], limit: 2, dir: undefined, yes: true };
  expect(await cli.ask({ ...one, options })).toEqual({
    document: {
      asked: [
        "notes",
        "one",
        "a",
        "0",
        "--tag",
        "a",
        "--tag",
        "b",
        "--discovery",
        '{"name":"x"}',
        "--limit",
        "2",
      ].concat("--yes", "--format", "json"),
    },
  });
  expect(await cli.ask(list({ discovery: [] }))).toEqual({
    document: { asked: ["notes", "list", "--no-discovery", "--format", "json"] },
  });
  const refusing = commandLine(PROGRAM, COMMANDS, { ...process.env, STAND_IN_SAYS: "refusal" });
  expect(await refusing.ask(one)).toEqual({ refused: "standin: error: there is no such note", exit_code: 2 });
  expect((await why(cli.ask({ ...one, function: "notes_all" }))).message).toBe("no command answers notes_all");
  expect((await why(run(join(import.meta.dir, "absent"), []))).code).toBe("ENOENT");
});

test("a driver's answers come in the order asked, and one that fails or ends is told of at once", async () => {
  const started = sdk("made-up", [PROGRAM, DRIVER, join(import.meta.dir, "made-up-sdk.ts")], process.env);
  const answers = await Promise.all([started.ask(one), started.ask(list({ refuse: true })), started.ask(one)]);
  const document = { operands: ["a", 0], options: {} };
  expect(answers).toEqual([{ document }, { refused: "no notes", exit_code: 2 }, { document }]);
  expect((await why(started.ask(list({})))).message).toBe("made-up: Error: it broke");
  const unknown = await why(started.ask({ ...one, function: "notes_all" }));
  expect(unknown.message).toContain("it has no function for notes_all");
  await started.ask(one);
  started.stop();

  const ending = sdk("ending", [PROGRAM, "-e", "process.exit(4)"], process.env);
  const ended = "the ending driver ended with 4";
  expect((await why(ending.ask(one))).message).toBe(ended);
  expect((await why(ending.ask(one))).message).toBe(ended);
});

test("an SDK that answers otherwise, and an option whose loss nobody would see, are each named", async () => {
  const asker = (language: string, answer: (asked: Asked) => Answer): Asker => ({
    language,
    ask: async (asked) => answer(asked),
  });
  const given = ({ options: { tag, dir } }: Asked): Answer =>
    dir ? { document: { tag, at: `${dir}/notes`, last_reached: String(dir) } } : { document: { tag } };
  const cli = asker("command line", given);
  const cases: Case[] = [
    { ...list({ tag: "a" }), unlike: {} },
    { ...list({ tag: "b" }), unlike: null, changes: true },
  ];
  let copies = 0;
  const copy = () => `copy-${++copies}`;
  expect(await disagreements(cases, cli, [asker("TypeScript", given)], copy)).toEqual([]);
  expect(copies).toBe(2);

  const dropping = asker("Python", ({ options, ...asked }) => given({ ...asked, options: { ...options, tag: null } }));
  expect(await disagreements(cases.slice(0, 1), cli, [asker("TypeScript", given), dropping], copy)).toEqual([
    'Python: notes_list([{"tag":"a"}])\n  {"document":{"tag":null}}\n  not {"document":{"tag":"a"}}',
  ]);
  expect(await disagreements([{ ...list({ tag: "a" }), unlike: { tag: "a" } }], cli, [], copy)).toEqual([
    'notes_list([{"tag":"a"}]) is answered the same without its option',
  ]);

  // Only a library speaks without the command's name before its words.
  const refusing = (words: string) => () => ({ refused: words, exit_code: 2 });
  const refused = asker("command line", refusing("standin: error: no such note"));
  const said = ["Rust", "Python"].map((language) => asker(language, refusing("no such note")));
  const [wrong, ...rest] = await disagreements([{ ...one, unlike: null }], refused, said, copy);
  expect(wrong).toStartWith("Python: notes_one");
  expect(rest).toEqual([]);
});
