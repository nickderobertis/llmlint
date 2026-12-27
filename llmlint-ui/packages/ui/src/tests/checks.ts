import type { Documents } from "@llmlint/test-sdk/types";
import { checkNamed } from "../data/checks.ts";
import { SCHEMAS, type SchemaName } from "../generated/llmlint-test.ts";
import { type Check, checkOf, schemaOf, TEXT_OR_NULL, wordOf } from "../shared/check.ts";
import type { TestAvailability } from "./types.ts";

/** Holds a value to llmlint-test's own schema of the document `name`, and what it carries of
 * llmlint's to llmlint's. */
export function documentCheck<Name extends SchemaName>(name: Name): Check<Documents[Name]> {
  return checkOf(SCHEMAS.properties[name], SCHEMAS.$defs, checkNamed);
}

/** What `/tests` answers, which is no document of llmlint-test's and so has no schema of its. */
export const availabilityCheck: Check<TestAvailability> = checkOf(
  schemaOf<TestAvailability>({
    state: wordOf({ available: true, absent: true, unreadable: true }),
    version: TEXT_OR_NULL,
    needs: TEXT_OR_NULL,
  }),
);
