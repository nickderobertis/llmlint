import { readFileSync } from "node:fs";
import type { Documents } from "@llmlint/sdk/types";
import type { Documents as TestDocuments } from "@llmlint/test-sdk/types";

type Name<All> = Extract<keyof All, string>;
/** An example is named for its document, with what sets it apart after a dot. */
type DocumentOf<All, File extends string> = File extends `${infer Base}.${string}`
  ? Base extends keyof All
    ? All[Base]
    : never
  : File extends keyof All
    ? All[File]
    : never;

// Each repository's own checks hold these files to the types they are read as.
const read = (folder: string, file: string): unknown =>
  JSON.parse(readFileSync(new URL(`../../../../${folder}/${file}.json`, import.meta.url), "utf8"));

/** One of llmlint's committed example documents, such as `history-run.errored`. */
export function example<File extends Name<Documents> | `${Name<Documents>}.${string}`>(file: File) {
  return read("tests/fixtures/history_documents", file) as DocumentOf<Documents, File>;
}

/** One of llmlint-test's committed example documents, such as `test-suite.errored`. */
export function testExample<File extends Name<TestDocuments> | `${Name<TestDocuments>}.${string}`>(file: File) {
  return read("llmlint-test/tests/fixtures/history_documents", file) as DocumentOf<TestDocuments, File>;
}
