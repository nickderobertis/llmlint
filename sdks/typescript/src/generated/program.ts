/* Generated from tools/typescript/src/program.ts. Do not edit. */
import { execFile } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { delimiter, dirname, join } from "node:path";
import { Ajv2020, type ValidateFunction } from "ajv/dist/2020.js";
import type { Location } from "./settings.ts";

/** Why a program gave no answer. */
export class ProgramError extends Error {
  /** The code the program refused with; `null` where it did not run to a refusal. */
  readonly exitCode: number | null;

  constructor(message: string, exitCode: number | null, options?: ErrorOptions) {
    super(message, options);
    this.name = new.target.name;
    this.exitCode = exitCode;
  }
}

/** A command that prints one document, and every option it takes. */
export interface Question<Options> {
  readonly command: readonly string[];
  /** Its document's name in the schema bundle. */
  readonly document: string;
  readonly options: { readonly [Name in Exclude<keyof Options, "program">]-?: true };
}

/** The program an SDK asks, and how it is found. */
export interface Installed {
  readonly name: string;
  /** The environment variable naming the program to run. */
  readonly variable: string;
  /** The npm package whose launcher runs it. */
  readonly package: string;
  /** The module the package is looked for beside. */
  readonly beside: string;
  readonly schemas: object;
  readonly refusal: new (message: string, exitCode: number | null, options?: ErrorOptions) => ProgramError;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The launcher script of the package at `manifest`. */
function launcher({ name }: Installed, manifest: string): string {
  const read: unknown = JSON.parse(readFileSync(manifest, "utf8"));
  const script = isRecord(read) && isRecord(read.bin) ? read.bin[name] : undefined;
  if (typeof script !== "string") throw new Error(`${manifest} has no command named ${name}`);
  return join(dirname(manifest), script);
}

/** The first folder on `PATH` holding `file`. */
const onPath = (file: string) =>
  (process.env.PATH ?? "").split(delimiter).find((folder) => folder && existsSync(join(folder, file)));

/** The program to start and its first arguments. */
function found(program: Installed, explicit: string | undefined): string[] {
  const named = explicit ?? process.env[program.variable];
  if (named) return [named];
  let manifest: string | undefined;
  try {
    manifest = createRequire(program.beside).resolve(`${program.package}/package.json`);
  } catch {
    // Not installed beside the SDK. On Windows npm's global command is a `.cmd` only a shell can start,
    // and the package is in the folder it is in.
    const shim = process.platform === "win32" && !onPath(`${program.name}.exe`) && onPath(`${program.name}.cmd`);
    manifest = shim ? join(shim, "node_modules", program.package, "package.json") : undefined;
  }
  return manifest ? [process.execPath, launcher(program, manifest)] : [program.name];
}

/**
 * `options` as flags. A name and its value are one argument, so a value beginning with a dash is
 * never read as another flag.
 */
function flags(known: object, options: object): string[] {
  return Object.entries(options).flatMap(([name, value]: [string, unknown]) => {
    if (name === "program") return [];
    if (!Object.hasOwn(known, name)) throw new TypeError(`no option is named ${name}`);
    if (value === undefined || value === false) return [];
    if (name === "discovery" && Array.isArray(value) && value.length === 0) return ["--no-discovery"];
    const flag = `--${name.replaceAll("_", "-")}`;
    if (value === true) return [flag];
    return [value].flat().map((each) => `${flag}=${isRecord(each) ? JSON.stringify(each) : each}`);
  });
}

interface Ended {
  readonly code: number | null;
  readonly signal: string | null;
  readonly stdout: string;
  readonly stderr: string;
}

function run([file = "", ...args]: readonly string[]): Promise<Ended> {
  return new Promise((ended, failed) => {
    const options = { encoding: "utf8", maxBuffer: Number.POSITIVE_INFINITY, windowsHide: true } as const;
    const child = execFile(file, args, options, (error, stdout, stderr) => {
      // A program that could not be started has a word for its code.
      if (typeof error?.code === "string") return failed(error);
      ended({ code: error ? (error.code ?? null) : 0, signal: error?.signal ?? null, stdout, stderr });
    });
    child.stdin?.end();
  });
}

/** Ask `program` its questions, each answer held to its document's schema. */
export function asking(program: Installed) {
  const { name, refusal: Refusal } = program;
  // Formats are the widths of whole numbers, which JavaScript has none of.
  const ajv = new Ajv2020({ strict: false, validateFormats: false });
  ajv.addSchema(program.schemas, "bundle");
  const checks = new Map<string, ValidateFunction>();
  const checkOf = (document: string) => {
    const check = checks.get(document) ?? ajv.compile({ $ref: `bundle#/properties/${document}` });
    checks.set(document, check);
    return check;
  };

  return async function ask<Document>(
    question: Question<never>,
    options: Location = {},
    operands: readonly (string | number)[] = [],
  ): Promise<Document> {
    const asked = [
      ...question.command,
      ...flags(question.options, options),
      "--format=json",
      ...(operands.length > 0 ? ["--", ...operands.map(String)] : []),
    ];
    let ended: Ended;
    try {
      ended = await run([...found(program, options.program), ...asked]);
    } catch (cause) {
      const why = cause instanceof Error ? cause.message : String(cause);
      throw new Refusal(
        `could not run ${name}: ${why}; install ${program.package}, or name the program with \`program\` or ${program.variable}`,
        null,
        { cause },
      );
    }
    const { code, signal, stdout, stderr } = ended;
    if (code !== 0) throw new Refusal(stderr.trim() || `${name} ended with ${signal ?? `exit code ${code}`}`, code);
    let document: unknown;
    try {
      document = JSON.parse(stdout);
    } catch (cause) {
      throw new Refusal(`${name} printed no ${question.document} document: ${cause}`, null, { cause });
    }
    const check = checkOf(question.document) as ValidateFunction<Document>; // The schema is what the type is generated from.
    if (check(document)) return document;
    throw new Refusal(
      `${name} printed no ${question.document} document: ${ajv.errorsText(check.errors, { dataVar: "it" })}`,
      null,
    );
  };
}
