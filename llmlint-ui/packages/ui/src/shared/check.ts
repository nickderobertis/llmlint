/** As much of JSON Schema as the tools' own document schemas use. */
export interface Schema {
  readonly $ref?: string;
  readonly type?: string | readonly string[];
  readonly const?: string | number;
  readonly enum?: readonly string[];
  readonly pattern?: string;
  readonly minimum?: number;
  readonly required?: readonly string[];
  readonly properties?: Schemas;
  readonly patternProperties?: Schemas;
  readonly items?: Schema;
  readonly anyOf?: readonly Schema[];
  readonly oneOf?: readonly Schema[];
  /** The name of a document of llmlint's own, in a document of another tool's. */
  readonly "x-llmlint-schema"?: string;
}

/** Every keyword `checkOf` holds a value to: exactly those `Schema` has. */
export const KEYWORDS: { readonly [Keyword in keyof Required<Schema>]: true } = {
  $ref: true,
  type: true,
  const: true,
  enum: true,
  pattern: true,
  minimum: true,
  required: true,
  properties: true,
  patternProperties: true,
  items: true,
  anyOf: true,
  oneOf: true,
  "x-llmlint-schema": true,
};

export interface Schemas {
  readonly [name: string]: Schema;
}

/** Carries a schema's type, and is never there: only the functions below make a schema that has it. */
declare const OF: unique symbol;

/** A schema of exactly `T`: one of a wider or a narrower type is no other's, `null` included. */
export type Exact<T> = Schema & { readonly [OF]: (value: T) => T };

// Each function below says in its own type what its keywords allow, which is all that OF records.
const exact = <T>(schema: Schema) => schema as Exact<T>;

interface TypeOf {
  string: string;
  number: number;
  integer: number;
  null: null;
}

/** A value of one of some types, by JSON Schema's names for them. */
export const typed = <const Name extends keyof TypeOf>(...names: Name[]) => exact<TypeOf[Name]>({ type: names });

export const ANYTHING = exact<unknown>({});

export const listOf = <T>(items: Exact<T>) => exact<readonly T[]>({ type: "array", items });

export const orNull = <T>(schema: Exact<T>) => exact<T | null>({ anyOf: [schema, { type: "null" }] });

/** Members of any name, each a `T`. */
export const namedOf = <T>(member: Exact<T>) =>
  exact<Readonly<Record<string, T>>>({ type: "object", patternProperties: { "": member } });

/** The schema of a member that may be absent. */
export interface Optional<T> {
  readonly optional: Exact<T>;
}

/** The members a type names, without those its index signature lets be anything. */
type Named<T> = keyof { [Name in keyof T as string extends Name ? never : Name]: T[Name] };

/**
 * The schema of a type no tool publishes one of. It gives every member of `T` a schema of exactly
 * its type, `Optional` where it may be absent, so any change to the type stops this compiling.
 */
export function schemaOf<T extends object>(
  members: {
    readonly [Name in Named<T>]-?: undefined extends T[Name] ? Optional<Exclude<T[Name], undefined>> : Exact<T[Name]>;
  },
): Exact<T> {
  const entries: [string, Schema | Optional<unknown>][] = Object.entries(members);
  return exact({
    type: "object",
    required: entries.flatMap(([name, member]) => ("optional" in member ? [] : [name])),
    properties: Object.fromEntries(
      entries.map(([name, member]) => [name, "optional" in member ? member.optional : member]),
    ),
  });
}

/** The schema of one of some words, every one of `Word` among them. */
export const wordOf = <Word extends string>(words: { readonly [Each in Word]: true }) =>
  exact<Word>({ enum: Object.keys(words) });

export const TEXT_OR_NULL = typed("string", "null");

/** Schemas by document name, and what they refer to. */
export interface SchemaBundle<Name extends string> {
  readonly properties: { readonly [Each in Name]: Schema };
  readonly $defs: Schemas;
}

/** What is wrong with a value, as where it is; nothing where it is a `T`. */
export type Check<T = unknown> = ((value: unknown, at: string) => string | undefined) & { readonly of?: T };

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** The type `value` has, as a schema names it. */
function isType(value: unknown, type: string): boolean {
  switch (type) {
    case "null":
      return value === null;
    case "array":
      return Array.isArray(value);
    case "object":
      return isRecord(value);
    case "integer":
      return Number.isSafeInteger(value);
    case "number":
      return Number.isFinite(value);
    default:
      return typeof value === type;
  }
}

function firstOf<T>(values: Iterable<T>, wrong: (value: T) => string | undefined): string | undefined {
  for (const value of values) {
    const found = wrong(value);
    if (found) return found;
  }
  return undefined;
}

/**
 * A check of `schema`, whose references are in `$defs`. A member no schema names is a later tool's,
 * and let be. `documents` checks what a schema says is another tool's document.
 */
export function checkOf<T>(
  schema: Schema,
  $defs: Schemas = {},
  documents: (name: string) => Check = () => () => undefined,
): Check<T> {
  const patterns = new Map<string, RegExp>();
  const matches = (pattern: string, value: string) => {
    const held = patterns.get(pattern) ?? new RegExp(pattern, "u");
    patterns.set(pattern, held);
    return held.test(value);
  };
  const check = (of: Schema, value: unknown, at: string): string | undefined => {
    const here = at || "the whole";
    if (of.$ref) return check($defs[of.$ref.slice("#/$defs/".length)] ?? {}, value, at);
    if (of["x-llmlint-schema"]) return documents(of["x-llmlint-schema"])(value, at);
    if (of.const !== undefined && value !== of.const) return here;
    if (of.enum && !of.enum.some((each) => each === value)) return here;
    if (of.type && ![of.type].flat().some((type) => isType(value, type))) return here;
    if (typeof value === "string" && of.pattern && !matches(of.pattern, value)) return here;
    if (typeof value === "number" && of.minimum !== undefined && value < of.minimum) return here;
    for (const branches of [of.anyOf, of.oneOf]) {
      const wrongs = branches?.map((branch) => check(branch, value, at)) ?? [];
      // Of the branches that all refuse it, the one that read furthest is the one that was meant.
      if (wrongs.length > 0 && !wrongs.includes(undefined)) {
        return wrongs.reduce((furthest, each) => ((each?.length ?? 0) > (furthest?.length ?? 0) ? each : furthest));
      }
    }
    const { items } = of;
    if (items && Array.isArray(value)) {
      return firstOf(value.entries(), ([index, each]) => check(items, each, `${at}[${index}]`));
    }
    if (!isRecord(value)) return undefined;
    const inside = (name: string) => (at ? `${at}.${name}` : name);
    const patterned = Object.entries(of.patternProperties ?? {});
    return (
      of.required?.filter((name) => !(name in value)).map(inside)[0] ??
      firstOf(Object.entries(value), ([name, each]) => {
        const member = of.properties?.[name] ?? patterned.find(([pattern]) => matches(pattern, name))?.[1];
        // Where names are held to a pattern, one that fits none is wrong, not a later tool's.
        if (!member) return patterned.length > 0 ? inside(name) : undefined;
        return check(member, each, inside(name));
      })
    );
  };
  return (value, at) => check(schema, value, at);
}

/** `value` as the whole number it says, from `least` up; nothing for any other text. */
export function wholeNumber(value: string | null | undefined, least: number): number | undefined {
  const read = value && /^\d+$/.test(value) ? Number(value) : Number.NaN;
  return Number.isSafeInteger(read) && read >= least ? read : undefined;
}
