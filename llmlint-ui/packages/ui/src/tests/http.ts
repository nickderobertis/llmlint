import { createClient, type HttpSourceOptions } from "../shared/http.ts";
import {
  availabilityCheck,
  caseCheck,
  casesCheck,
  evaluationsCheck,
  lintCheck,
  pruneCheck,
  suiteCheck,
  suitesCheck,
  usageCheck,
} from "./checks.ts";
import type { LlmlintTestDataSource } from "./types.ts";

/** A test data source asking a live llmlint-ui server's `/tests` routes, each filter as a query parameter. */
export function createHttpTestSource(options: HttpSourceOptions): LlmlintTestDataSource {
  const client = createClient(options);
  return {
    availability: (ask) => client.state("/tests", availabilityCheck, ask),
    suites: (query, ask) => client.get("/tests/suites", { ...query }, suitesCheck, ask),
    suite: (query, ask) => client.get("/tests/suite", { ...query }, suiteCheck, ask),
    cases: (query, ask) => client.get("/tests/cases", { ...query }, casesCheck, ask),
    case: (query, ask) => client.get("/tests/case", { ...query }, caseCheck, ask),
    evaluations: (query, ask) => client.get("/tests/evaluations", { ...query }, evaluationsCheck, ask),
    run: (query, ask) => client.get("/tests/run", { ...query }, lintCheck, ask),
    diff: (query, ask) => client.get("/tests/diff", { ...query }, lintCheck, ask),
    conversation: (query, ask) => client.get("/tests/conversation", { ...query }, lintCheck, ask),
    usage: (ask) => client.get("/tests/usage", {}, usageCheck, ask),
    prune: (query) => client.post("/tests/prune", query, pruneCheck),
  };
}
