// Compiled by client.test.ts into a program to ask in llmlint's place: it notes its arguments, then
// refuses, or prints the document it is told to.
import { readFileSync, writeFileSync } from "node:fs";

const { STAND_IN_ASKED = "", STAND_IN_ANSWER = "", STAND_IN_REFUSAL } = process.env;
writeFileSync(STAND_IN_ASKED, JSON.stringify(process.argv.slice(2)));
if (STAND_IN_REFUSAL) {
  process.stderr.write(`${STAND_IN_REFUSAL}\n`);
  process.exitCode = 2;
} else process.stdout.write(readFileSync(STAND_IN_ANSWER, "utf8"));
