// llmlint: ignore-file[e2e_not_mocked] the runs are judged by the repository's oneharness fixture, the one external boundary its suites stand in (AGENTS.md); llmlint, llmlint-test, the server, onevcs and the oneharness that reads conversations are real
// The made-up machine of llmlint-ui/tests/recorded, the programs over it, and the server
// a journey opens.
import { type ChildProcess, execFile, spawn } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

export const ROOT = resolve(fileURLToPath(new URL("../../../..", import.meta.url)));
/** Where this project's `build` leaves every program, optimized. */
export const BIN = join(ROOT, "target/history-scale/release");
export const built = (name: string) => join(BIN, name);
const BUN = process.env.LLMLINT_BUN ?? "bun";

/** A release `just bootstrap` installs, at the justfile's pin `recipe`. */
export function released(name: string, recipe: string): string {
  const justfile = readFileSync(join(ROOT, "justfile"), "utf8");
  const pin = new RegExp(`^${recipe} := "(.+)"$`, "m").exec(justfile)?.[1];
  if (!pin) throw new Error(`the justfile pins no ${recipe}`);
  return join(ROOT, `.dev/${name}-cli-${pin}/bin/${name}`);
}
export const ONEVCS = released("onevcs", "onevcs-cli-version");

type Environment = Record<string, string | undefined>;

const steering = /^(LLMLINT|ONEHARNESS|GIT|XDG)_/;
/** This process's environment without what steers the programs, and `home` in place of its own. */
export function environment(home: string): Environment {
  const inherited = Object.entries(process.env).filter(([name]) => !steering.test(name));
  return { ...Object.fromEntries(inherited), HOME: home };
}

export function run(program: string, args: readonly string[], env: Environment, cwd = ROOT): Promise<string> {
  return new Promise((done, failed) => {
    execFile(program, args, { cwd, env, maxBuffer: 1 << 28 }, (error, stdout, stderr) =>
      error && error.code !== 1
        ? failed(new Error(`${program} ${args.join(" ")}: ${stderr || error.message}`))
        : done(stdout),
    );
  });
}

/** What `record.mjs` says is where. */
interface About {
  root: string;
  home: string;
  history: string;
  suites: string;
  sessions: string;
  runs: Record<"passing" | "failing" | "billing" | "unkept", string>;
  suite_runs: Record<"first" | "second", string>;
  commits: Record<"start" | "float" | "parse" | "says", string>;
}

/** What a server is told beyond where this machine's histories are. */
export interface Serving {
  args?: readonly string[];
  env?: Environment;
  /** The onevcs to make links with; none where `null`. */
  onevcs?: string | null;
  /** The llmlint-test to ask; none where `null`. */
  llmlintTest?: string | null;
}

export interface Served {
  url: string;
  pid: number;
  stop: () => Promise<void>;
}

/** Starts `llmlint-ui serve` with `args`, and gives the address it prints. */
export async function start(args: readonly string[], env: Environment, cwd: string): Promise<Served> {
  const child: ChildProcess = spawn(built("llmlint-ui"), ["serve", "--bind", "127.0.0.1:0", ...args], {
    cwd,
    env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let errors = "";
  child.stderr?.on("data", (text) => {
    errors += text;
  });
  const ended = new Promise<void>((done) => child.once("exit", () => done()));
  const { stdout, pid } = child;
  if (!stdout || pid === undefined) throw new Error("llmlint-ui did not start");
  const line = await Promise.race([
    new Promise<string>((said) => createInterface({ input: stdout }).once("line", said)),
    ended.then(() => {
      throw new Error(`llmlint-ui ended: ${errors}`);
    }),
  ]);
  const url = /http:\/\/[^/]+/.exec(line)?.[0];
  if (!url) throw new Error(`llmlint-ui printed ${line} for its address`);
  return {
    url,
    pid,
    stop: () => {
      child.kill("SIGTERM");
      return ended;
    },
  };
}

/** One machine with its histories, recorded by the built programs. */
export class Machine {
  readonly #servers: Served[] = [];
  readonly about: About;
  readonly #folder: string;

  private constructor(folder: string, about: About) {
    this.#folder = folder;
    this.about = about;
  }

  static async recorded(): Promise<Machine> {
    const folder = realpathSync(mkdtempSync(join(tmpdir(), "llmlint-ui-explorer-")));
    const script = join(ROOT, "llmlint-ui/tests/recorded/record.mjs");
    const said = await run(BUN, [script, join(folder, "machine"), BIN], process.env);
    return new Machine(folder, JSON.parse(said));
  }

  at(...path: string[]): string {
    return join(this.about.root, ...path);
  }

  /** What llmlint-test is asked with here. */
  get testSettings(): string[] {
    return [`history.dir=${this.about.suites}`, `llmlint.bin=${built("llmlint")}`];
  }

  async serve({ args = [], env = {}, onevcs = ONEVCS, llmlintTest = built("llmlint-test") }: Serving = {}) {
    const all = ["--dir", this.about.history, ...args];
    if (onevcs) all.push("--onevcs", onevcs);
    if (llmlintTest) {
      all.push("--llmlint-test", llmlintTest);
      for (const set of this.testSettings) all.push("--llmlint-test-set", set);
    }
    // No program of the host's own is found by its name.
    const path = `${dirname(process.execPath)}:/usr/bin:/bin`;
    // The oneharness llmlint reads a test's conversations with, as an install brings one.
    const LLMLINT_ONEHARNESS_BIN = released("oneharness", "oneharness-cli-report-version");
    const given = { ...environment(this.about.home), PATH: path, LLMLINT_ONEHARNESS_BIN, ...env };
    const served = await start(all, given, this.about.home);
    this.#servers.push(served);
    return served;
  }

  async #ask<T>(program: string, args: readonly string[]): Promise<T> {
    return JSON.parse(await run(program, args, environment(this.about.home)));
  }

  /** What `llmlint history <args>` prints. */
  llmlint<T>(...args: string[]): Promise<T> {
    const over = ["--dir", this.about.history, "--format", "json"];
    return this.#ask(built("llmlint"), ["history", ...args, ...over]);
  }

  /** What `llmlint-test history <args>` prints. */
  llmlintTest<T>(...args: string[]): Promise<T> {
    const over = this.testSettings.flatMap((set) => ["--set", set]);
    return this.#ask(built("llmlint-test"), ["history", ...args, ...over, "--format", "json"]);
  }

  /** Lint the repository `name` once more, all its rules passing, by `llmlint`. */
  async lint(name: "shop" | "billing", llmlint = built("llmlint"), env: Environment = {}): Promise<void> {
    const pass = { holds: true, rationale: "All is well." };
    const verdicts = this.at("verdicts-now.json");
    const rules = ["errors_say", "docs_hold", "money_is_exact", "buttons_have_labels", "never_selected"];
    writeFileSync(verdicts, JSON.stringify(Object.fromEntries(rules.map((rule) => [rule, pass]))));
    const given = {
      ...environment(this.about.home),
      LLMLINT_ONEHARNESS_BIN: built("llmlint-mock-oneharness"),
      LLMLINT_HISTORY_DIR: this.about.history,
      LLMLINT_MOCK_VERDICTS: verdicts,
      ...env,
    };
    await run(llmlint, [], given, this.at(name));
  }

  /** A program that runs `script`. */
  program(name: string, script: string): string {
    const path = this.at("programs", name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, `#!/bin/sh\n${script}\n`);
    chmodSync(path, 0o755);
    return path;
  }

  async stop(): Promise<void> {
    await Promise.all(this.#servers.map((server) => server.stop()));
    rmSync(this.#folder, { recursive: true, force: true });
  }
}

/** An entry registering the test discovery plugin of llmlint, or of llmlint-test, told `options`. */
export function plugin(of: "llmlint" | "llmlint-test", ...options: string[]) {
  const folder = join(ROOT, of === "llmlint" ? "tests" : "llmlint-test/tests", "discovery-plugin");
  const command = [process.execPath, join(folder, "plugin.mjs"), join(folder, "documents"), ...options];
  return { name: "other-machine", command, env: ["PATH"] };
}
