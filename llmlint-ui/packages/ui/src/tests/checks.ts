import type { Documents } from "@llmlint/test-sdk";
import { checkNamed } from "../data/checks.ts";
import { SCHEMAS } from "../generated/llmlint-test.ts";
import { type Check, checkOf, type Schema, schemaOf, wordOf } from "../shared/check.ts";
import type { TestAvailability } from "./types.ts";

/** Holds a value to llmlint-test's own schema of the document `name`, and what it carries of
 * llmlint's to llmlint's. */
export function documentCheck<Name extends keyof Documents>(name: Name): Check<Documents[Name]> {
  return checkOf(SCHEMAS.properties[name] ?? {}, SCHEMAS.$defs, checkNamed);
}

const words: Schema = { type: ["string", "null"] };

/** What `/tests` answers, which is no document of llmlint-test's and so has no schema of its. */
export const availabilityCheck: Check<TestAvailability> = checkOf(
  schemaOf<TestAvailability>({
    state: wordOf<TestAvailability["state"]>({ available: true, absent: true, unreadable: true }),
    version: words,
    needs: words,
  }),
);
