/**
 * What a suite holds a tool's SDKs to: each asks the built program the same question the suite asks
 * it on the command line, and gives the same document. Knows no tool.
 */

/** A question by the SDKs' names: `history_runs`, and each option as its flag has it. */
export interface Asked {
  readonly function: string;
  readonly operands: readonly (string | number)[];
  readonly options: Readonly<Record<string, unknown>>;
}

/** What was answered, or the words and the exit code it was refused with. */
export type Answer = { document: unknown } | { refused: string; exit_code: number | null };

export interface Asker {
  readonly language: string;
  ask(asked: Asked): Promise<Answer>;
}

type Environment = Readonly<Record<string, string | undefined>>;

/** `asked` as a person types it, each flag apart from its value. */
export function typed(command: readonly string[], { operands, options }: Asked): string[] {
  const flags = Object.entries(options).flatMap(([name, value]) => {
    if (value === undefined || value === false) return [];
    if (name === "discovery" && Array.isArray(value) && value.length === 0) return ["--no-discovery"];
    const flag = `--${name.replaceAll("_", "-")}`;
    if (value === true) return [flag];
    return [value].flat().flatMap((each) => [flag, typeof each === "object" ? JSON.stringify(each) : String(each)]);
  });
  return [...command, ...operands.map(String), ...flags, "--format", "json"];
}

/** Shorter than the time any suite gives a test, so that what hung is named and not the test. */
const LIMIT_MS = 45_000;

/** What `program` says and exits with. One that cannot start, is ended by a signal or outlasts `limit` rejects. */
export async function run(
  program: string,
  args: readonly string[],
  env: Environment = process.env,
  cwd = process.cwd(),
  limit = LIMIT_MS,
) {
  const child = started(program, args, env, cwd);
  const printed = { stdout: "", stderr: "" };
  const failure = (what: string) =>
    new Error(`${[program, ...args].join(" ")} ${what}, having printed:\n${printed.stdout}${printed.stderr}`);
  const read = async (stream: keyof typeof printed) => {
    for await (const text of child[stream].pipeThrough(new TextDecoderStream())) printed[stream] += text;
  };
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Raced, as a child of its own may hold the outputs open after the program is ended.
  const late = new Promise<never>((_, failed) => {
    timer = setTimeout(() => {
      child.kill("SIGKILL");
      failed(failure(`did not end within ${limit} ms`));
    }, limit);
  });
  try {
    const [code] = await Promise.race([late, Promise.all([child.exited, read("stdout"), read("stderr")])]);
    if (child.signalCode) throw failure(`was ended by ${child.signalCode}`);
    return { code, ...printed };
  } finally {
    clearTimeout(timer);
  }
}

function started(program: string, args: readonly string[], env: Environment, cwd: string) {
  try {
    // Not node:child_process: under `bun test` on macOS it can lose the exit of a child that ends at
    // once, and the caller waits for ever. https://github.com/oven-sh/bun/issues/45483
    return Bun.spawn([program, ...args], { env, cwd, stdin: "ignore", stdout: "pipe", stderr: "pipe" });
  } catch (cause) {
    throw new Error(`could not start ${program}: ${cause instanceof Error ? cause.message : cause}`, { cause });
  }
}

/** The command line itself, `commands` naming the command behind each function. */
export function commandLine(
  program: string,
  commands: Readonly<Record<string, readonly string[]>>,
  env: Environment,
): Asker {
  return {
    language: "command line",
    async ask(asked) {
      const command = commands[asked.function];
      if (!command) throw new Error(`no command answers ${asked.function}`);
      const { code, stdout, stderr } = await run(program, typed(command, asked), env);
      return code === 0 ? { document: JSON.parse(stdout) } : { refused: stderr.trim(), exit_code: code };
    },
  };
}

/** An SDK behind a driver that answers one line of JSON with another, in the order asked. */
export function sdk(language: string, driver: readonly string[], env: Environment): Asker & { stop(): void } {
  const child = Bun.spawn([...driver], { env, stdin: "pipe", stdout: "pipe", stderr: "inherit" });
  const waiting: { answered: (answer: Answer) => void; failed: (why: Error) => void }[] = [];
  let ended: Error | undefined;
  const take = (line: string) => {
    const next = waiting.shift();
    const answer = JSON.parse(line);
    if ("failed" in answer) next?.failed(new Error(`${language}: ${answer.failed}`));
    else next?.answered(answer);
  };
  const read = async () => {
    let text = "";
    for await (const chunk of child.stdout.pipeThrough(new TextDecoderStream())) {
      const lines = (text + chunk).split("\n");
      text = lines.pop() ?? "";
      lines.forEach(take);
    }
    ended = new Error(`the ${language} driver ended with ${await child.exited}`);
    for (const { failed } of waiting.splice(0)) failed(ended);
  };
  void read();
  return {
    language,
    ask: ({ function: name, operands, options }) =>
      new Promise((answered, failed) => {
        if (ended) return failed(ended);
        waiting.push({ answered, failed });
        child.stdin.write(`${JSON.stringify({ function: name, operands, options })}\n`);
        child.stdin.flush();
      }),
    stop: () => void child.stdin.end(),
  };
}

/** A command's own subcommands, flags and count of operands, as its help lists them. */
export async function surface(program: string, command: readonly string[]) {
  const { stdout } = await run(program, [...command, "--help"]);
  const section = stdout.split(/^Commands:$/m)[1]?.split(/^\S/m)[0] ?? "";
  const usage = stdout.match(/^Usage: .*$/m)?.[0] ?? "";
  return {
    commands: [...section.matchAll(/^ {2}([a-z][a-z-]*)/gm)].flatMap(([, name]) =>
      name && name !== "help" ? [name] : [],
    ),
    flags: [...stdout.matchAll(/^ {2,6}(?:-\w, )?--([a-z][a-z-]*)/gm)].flatMap(([, name]) =>
      name && name !== "help" ? [name] : [],
    ),
    operands: usage.replace(/\[OPTIONS\]|<--.*$|--[a-z-]+ <[A-Z]+>/g, "").match(/<[A-Z]+>/g)?.length ?? 0,
  };
}

/**
 * What of a program's command line no case asks: a command no function answers, a flag no case
 * gives, and an operand none has. Empty where the cases, and so every SDK that passes them, cover it.
 */
export async function unasked(
  program: string,
  commands: Readonly<Record<string, readonly string[]>>,
  group: readonly string[],
  cases: readonly Asked[],
  apart: Readonly<Record<string, readonly string[]>> = {},
): Promise<string[]> {
  const answered = new Set(Object.values(commands).map((command) => command.join(" ")));
  const listed = (await surface(program, group)).commands.map((name) => [...group, name].join(" "));
  const missing = listed.filter((command) => !answered.has(command));
  for (const [name, command] of Object.entries(commands)) {
    const asked = cases.filter((each) => each.function === name);
    const given = new Set(asked.flatMap((each) => typed([], each)).filter((word) => word.startsWith("--")));
    const { flags, operands } = await surface(
      program,
      command.filter((word) => !word.startsWith("--")),
    );
    const skipped = new Set([...command, ...(apart[name] ?? [])]);
    missing.push(
      ...flags
        .map((flag) => `--${flag}`)
        .filter((flag) => !given.has(flag) && !skipped.has(flag))
        .map((flag) => `${command.join(" ")} ${flag}`),
    );
    if (!asked.some((each) => each.operands.length === operands))
      missing.push(`${command.join(" ")} with ${operands} operands`);
  }
  return missing;
}

/** A question every SDK is asked, and the command line beside them. */
export interface Case extends Asked {
  /** Options that give another answer, so that one an SDK drops cannot pass; `null` where nothing in the document can tell. */
  readonly unlike: Asked["options"] | null;
  /** It changes the history its `dir` names, so each asker has a copy of its own. */
  readonly changes?: boolean;
}

/** Whether an SDK said what the command did. A library's own words are the command's without its name. */
export function agree(printed: Answer, given: Answer, language: string): boolean {
  if (language === "Rust" && "refused" in printed && "refused" in given) {
    return printed.refused.includes(given.refused) && printed.exit_code === given.exit_code;
  }
  return Bun.deepEquals(printed, given, true);
}

/** `answer` without what is each asker's own: its copy of the history, and when it asked. */
function shared(answer: Answer, folder?: string): Answer {
  const text = JSON.stringify(answer).replace(/"last_reached":"[^"]+"/g, '"last_reached":"then"');
  return JSON.parse(folder ? text.replaceAll(JSON.stringify(folder).slice(1, -1), "its copy") : text);
}

/**
 * Where an SDK answers one of `cases` with something else than the command line does, and each case
 * answered the same without its option. `copy` gives a new copy of the history.
 */
export async function disagreements(
  cases: readonly Case[],
  cli: Asker,
  sdks: readonly Asker[],
  copy: () => string,
  agrees = agree,
): Promise<string[]> {
  const answered = async (asker: Asker, each: Case, options = each.options) => {
    const folder = each.changes ? copy() : undefined;
    return shared(await asker.ask({ ...each, options: folder ? { ...options, dir: folder } : options }), folder);
  };
  const wrong: string[] = [];
  const compare = async (one: Case) => {
    const question = `${one.function}(${JSON.stringify([...one.operands, one.options])})`;
    const [printed, unlike, ...given] = await Promise.all([
      answered(cli, one),
      one.unlike && answered(cli, one, one.unlike),
      ...sdks.map(async (asker) => ({ language: asker.language, answer: await answered(asker, one) })),
    ]);
    if (Bun.deepEquals(printed, unlike)) wrong.push(`${question} is answered the same without its option`);
    for (const { language, answer } of given) {
      if (agrees(printed, answer, language)) continue;
      wrong.push(`${language}: ${question}\n  ${JSON.stringify(answer)}\n  not ${JSON.stringify(printed)}`);
    }
  };
  // A few at a time: each is a program for every asker.
  const left = [...cases];
  const some = Array.from({ length: 6 }, async () => {
    for (let one = left.shift(); one !== undefined; one = left.shift()) await compare(one);
  });
  await Promise.all(some);
  return wrong;
}
