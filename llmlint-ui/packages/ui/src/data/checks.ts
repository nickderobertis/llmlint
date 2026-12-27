import type { Documents } from "@llmlint/sdk/types";
import { SCHEMAS, type SchemaName } from "../generated/llmlint.ts";
import { type Check, checkOf, schemaOf, TEXT_OR_NULL, wordOf } from "../shared/check.ts";
import { LINK_STATES } from "../shared/questions.ts";
import type { Links } from "./types.ts";

const isSchemaName = (name: string): name is SchemaName => Object.hasOwn(SCHEMAS.properties, name);

/** Holds a value to llmlint's own schema of a document, named as another tool's schema does. */
export function checkNamed(name: string): Check {
  if (!isSchemaName(name)) throw new Error(`this library holds no schema of llmlint’s ${name}`);
  return documentCheck(name);
}

/** Holds a value to llmlint's own schema of the document `name`. */
export function documentCheck<Name extends SchemaName>(name: Name): Check<Documents[Name]> {
  return checkOf(SCHEMAS.properties[name], SCHEMAS.$defs);
}

/** What `/links` answers, which is no document of llmlint's and so has no schema of its. */
export const linksCheck: Check<Links> = checkOf(
  schemaOf<Links>({
    state: wordOf(LINK_STATES),
    reason: TEXT_OR_NULL,
    found: TEXT_OR_NULL,
    needs: TEXT_OR_NULL,
  }),
);
