import type { Documents } from "@llmlint/sdk";
import { SCHEMAS } from "../generated/llmlint.ts";
import { type Check, checkOf, type Schema, schemaOf, wordOf } from "../shared/check.ts";
import type { Links } from "./types.ts";

/** Holds a value to llmlint's own schema of a document, named as another tool's schema does. */
export function checkNamed<T>(name: string): Check<T> {
  return checkOf(SCHEMAS.properties[name] ?? {}, SCHEMAS.$defs);
}

/** Holds a value to llmlint's own schema of the document `name`. */
export function documentCheck<Name extends keyof Documents>(name: Name): Check<Documents[Name]> {
  return checkNamed(name);
}

const words: Schema = { type: ["string", "null"] };

/** What `/links` answers, which is no document of llmlint's and so has no schema of its. */
export const linksCheck: Check<Links> = checkOf(
  schemaOf<Links>({
    state: wordOf<Links["state"]>({ ready: true, pending: true, unavailable: true }),
    reason: words,
    found: words,
    needs: words,
  }),
);
