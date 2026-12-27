/**
 * Asks a TypeScript SDK what a conformance suite asks, a line of JSON for each question: the
 * protocol of tools/python/sdk_tools/driver.py. `bun driver.ts <module>`.
 */
import { createInterface } from "node:readline";

const sdk: Record<string, unknown> = await import(process.argv[2] ?? "");

async function answer(line: string): Promise<object> {
  const { function: name, operands, options } = JSON.parse(line);
  const asked = sdk[name.replace(/_([a-z])/g, (_: string, letter: string) => letter.toUpperCase())];
  if (typeof asked !== "function") return { failed: `it has no function for ${name}` };
  try {
    return { document: await asked(...operands, options) };
  } catch (error) {
    if (error instanceof Error && "exitCode" in error) return { refused: error.message, exit_code: error.exitCode };
    return { failed: String(error) };
  }
}

for await (const line of createInterface({ input: process.stdin })) console.log(JSON.stringify(await answer(line)));
