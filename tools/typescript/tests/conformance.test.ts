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
    (error: Error) => error,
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
});

test("a program is run to its end, whatever it exits with, and is given no input", async () => {
  const script = `
    const typed = await Bun.stdin.text();
    process.stdout.write("é".repeat(300_000));
    process.stderr.write(JSON.stringify({ typed, set: process.env.SET, cwd: process.cwd() }));
    process.exitCode = 3;`;
  const { code, stdout, stderr } = await run(PROGRAM, ["-e", script], { ...process.env, SET: "yes" }, import.meta.dir);
  expect({ code, whole: stdout === "é".repeat(300_000) }).toEqual({ code: 3, whole: true });
  expect(JSON.parse(stderr)).toEqual({ typed: "", set: "yes", cwd: import.meta.dir });
});

test("a program that cannot start or does not end is named, with what it had printed", async () => {
  const absent = join(import.meta.dir, "absent");
  expect((await why(run(absent, []))).message).toStartWith(`could not start ${absent}: `);

  const waiting = 'process.stdout.write("so far"); process.stderr.write(", so good"); setInterval(() => {}, 1000);';
  const late = await why(run(PROGRAM, ["-e", waiting], process.env, undefined, 5_000));
  expect(late.message).toBe(`${PROGRAM} -e ${waiting} did not end within 5000 ms, having printed:\nso far, so good`);
});

// Windows has no signals: a program ended there exits with a code.
test.skipIf(process.platform === "win32")("a program ended by a signal is named with it", async () => {
  const ended = await why(run(PROGRAM, [STAND_IN], { ...process.env, STAND_IN_SAYS: "signal" }));
  expect(ended.message).toBe(`${PROGRAM} ${STAND_IN} was ended by SIGKILL, having printed:\n`);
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
