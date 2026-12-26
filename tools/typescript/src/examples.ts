import { readdirSync, readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import ts from "typescript";

/**
 * The type errors of example documents held to a tool's generated types, each named by its example.
 *
 * `examples` maps an example's name (`history-run.errored`) to its text; the part before the first
 * dot is its document's name. Each is compiled as a literal of its document's type, where a missing
 * member, an unknown one and a word outside a union are all errors: an imported `.json` would widen
 * its strings and let the last two through. Text that is not JSON throws.
 */
export function exampleTypeErrors(types: string, examples: ReadonlyMap<string, string>): string[] {
  const module = `./${basename(types, ".ts")}.ts`;
  const sources = new Map(
    [...examples].map(([name, text]): [string, string] => {
      const document = JSON.stringify(name.split(".")[0]);
      const source = `import type { Documents } from ${JSON.stringify(module)};\nexport const example: Documents[${document}] = ${literal(name, text)};\n`;
      return [join(dirname(types), `${name}.example.ts`), source];
    }),
  );
  const options: ts.CompilerOptions = {
    strict: true,
    exactOptionalPropertyTypes: true,
    noEmit: true,
    allowImportingTsExtensions: true,
    module: ts.ModuleKind.Preserve,
    moduleResolution: ts.ModuleResolutionKind.Bundler,
    target: ts.ScriptTarget.ES2023,
    types: [],
  };
  const host = ts.createCompilerHost(options);
  // The compiler asks for paths with `/` on every platform.
  const written = new Map([...sources].map(([path, source]) => [path.replaceAll("\\", "/"), source]));
  const { fileExists, getSourceFile } = host;
  host.fileExists = (path) => written.has(path) || fileExists(path);
  host.getSourceFile = (path, languageVersion, ...rest) => {
    const source = written.get(path);
    return source === undefined
      ? getSourceFile(path, languageVersion, ...rest)
      : ts.createSourceFile(path, source, languageVersion);
  };
  const program = ts.createProgram([...written.keys()], options, host);
  return ts.getPreEmitDiagnostics(program).map((diagnostic) => {
    const where = basename(diagnostic.file?.fileName ?? types, ".example.ts");
    return `${where}: ${ts.flattenDiagnosticMessageText(diagnostic.messageText, "\n")}`;
  });
}

/** An example's JSON as a TypeScript literal: parsed first, so no other TypeScript is compiled. */
function literal(name: string, text: string): string {
  try {
    return JSON.stringify(JSON.parse(text));
  } catch (cause) {
    throw new Error(`${name}: not JSON: ${cause}`, { cause });
  }
}

/** [`exampleTypeErrors`] over every `.json` file in `directory`. */
export function exampleTypeErrorsIn(types: string, directory: string): string[] {
  const names = readdirSync(directory).filter((file) => file.endsWith(".json"));
  if (names.length === 0) throw new Error(`no example documents in ${directory}`);
  return exampleTypeErrors(
    types,
    new Map(names.map((file) => [basename(file, ".json"), readFileSync(join(directory, file), "utf8")])),
  );
}
