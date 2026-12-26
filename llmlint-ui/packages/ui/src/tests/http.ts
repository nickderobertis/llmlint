import { createClient, type HttpSourceOptions } from "../shared/http.ts";
import { availabilityCheck, documentCheck } from "./checks.ts";
import type { LlmlintTestDataSource } from "./types.ts";

/** A test data source asking a live llmlint-ui server's `/tests` routes, each filter as a query parameter. */
export function createHttpTestSource(options: HttpSourceOptions): LlmlintTestDataSource {
  const client = createClient(options);
  return {
    availability: (ask) => client.state("/tests", availabilityCheck, ask),
    suites: (query, ask) => client.get("/tests/suites", { ...query }, documentCheck("test-suites"), ask),
    suite: (query, ask) => client.get("/tests/suite", { ...query }, documentCheck("test-suite"), ask),
    cases: (query, ask) => client.get("/tests/cases", { ...query }, documentCheck("test-cases"), ask),
    case: (query, ask) => client.get("/tests/case", { ...query }, documentCheck("test-case"), ask),
    evaluations: (query, ask) => client.get("/tests/evaluations", { ...query }, documentCheck("test-evaluations"), ask),
    run: (query, ask) => client.get("/tests/run", { ...query }, documentCheck("test-lint"), ask),
    diff: (query, ask) => client.get("/tests/diff", { ...query }, documentCheck("test-lint"), ask),
    conversation: (query, ask) => client.get("/tests/conversation", { ...query }, documentCheck("test-lint"), ask),
    usage: (ask) => client.get("/tests/usage", {}, documentCheck("test-usage"), ask),
    prune: (query) => client.post("/tests/prune", query, documentCheck("test-prune")),
  };
}
