// Checks of what a server answers. Each is typed by the document it checks, so a member the SDKs'
// types gain, lose or change stops this package compiling until its check says the same.

/** What is wrong with a value, as where it is; nothing where it is a `T`. */
export type Check<T> = ((value: unknown, at: string) => string | undefined) & { readonly of?: T };

export const text: Check<string> = (value, at) => (typeof value === "string" ? undefined : at);
export const number: Check<number> = (value, at) => (Number.isFinite(value) ? undefined : at);
export const flag: Check<boolean> = (value, at) => (typeof value === "boolean" ? undefined : at);
export const anything: Check<unknown> = () => undefined;

/** Exactly one of some words, for what is looked up by them. */
export const oneOf =
  <const T extends string | number>(...words: readonly T[]): Check<T> =>
  (value, at) =>
    words.some((word) => word === value) ? undefined : at;

export const maybe =
  <T>(check: Check<T>): Check<T | null> =>
  (value, at) =>
    value === null ? undefined : check(value, at);

export const list =
  <T>(check: Check<T>): Check<T[]> =>
  (value, at) => {
    if (!Array.isArray(value)) return at;
    for (const [index, each] of value.entries()) {
      const wrong = check(each, `${at}[${index}]`);
      if (wrong) return wrong;
    }
    return undefined;
  };

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** An object with every member of `T`; one it has beside them is a later tool's, and let be. */
export const object =
  <T extends object>(members: { readonly [Name in keyof T]-?: Check<T[Name]> }): Check<T> =>
  (value, at) => {
    if (!isRecord(value)) return at || "the whole";
    for (const [name, check] of Object.entries<Check<unknown>>(members)) {
      const wrong = check(value[name], at ? `${at}.${name}` : name);
      if (wrong) return wrong;
    }
    return undefined;
  };

/** An object of any names, each holding a `T`. */
export const named =
  <T>(check: Check<T>): Check<{ [name: string]: T }> =>
  (value, at) => {
    if (!isRecord(value)) return at;
    return Object.entries(value)
      .map(([name, each]) => check(each, `${at}.${name}`))
      .find((wrong) => wrong !== undefined);
  };

/** `value` as the whole number it says, from `least` up; nothing for any other text. */
export function wholeNumber(value: string | null | undefined, least: number): number | undefined {
  const read = value && /^\d+$/.test(value) ? Number(value) : Number.NaN;
  return Number.isSafeInteger(read) && read >= least ? read : undefined;
}
