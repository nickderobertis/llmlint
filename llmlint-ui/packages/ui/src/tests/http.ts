import { createClient, type HttpSourceOptions } from "../shared/http.ts";
import type { LlmlintTestDataSource } from "./types.ts";

const text = (value: unknown) => (typeof value === "string" ? value : null);

/** A test data source asking a live llmlint-ui server's `/tests` routes, each filter as a query parameter. */
export function createHttpTestSource(options: HttpSourceOptions): LlmlintTestDataSource {
  const client = createClient(options);
  const lint = ["suite", "case", "unavailable"];
  return {
    availability: async (ask) => {
      const { state, version, needs } = await client.state("/tests", ask);
      return {
        // Whatever else a later server may say, it is not that llmlint-test can be read here.
        state: state === "available" || state === "absent" ? state : "unreadable",
        version: text(version),
        needs: text(needs),
      };
    },
    suites: (query, ask) => client.get("/tests/suites", { ...query }, ["discovery", "rows", "next_cursor"], ask),
    suite: (query, ask) => client.get("/tests/suite", { ...query }, ["id", "cases"], ask),
    cases: (query, ask) => client.get("/tests/cases", { ...query }, ["discovery", "rows", "next_cursor"], ask),
    case: (query, ask) => client.get("/tests/case", { ...query }, ["name", "rules", "runs"], ask),
    evaluations: (query, ask) =>
      client.get("/tests/evaluations", { ...query }, ["rule", "versions", "evaluations"], ask),
    run: (query, ask) => client.get("/tests/run", { ...query }, [...lint, "run"], ask),
    diff: (query, ask) => client.get("/tests/diff", { ...query }, [...lint, "diff"], ask),
    conversation: (query, ask) => client.get("/tests/conversation", { ...query }, [...lint, "conversation"], ask),
    usage: (ask) => client.get("/tests/usage", {}, ["bytes", "repositories", "discovered"], ask),
    prune: (query) => client.post("/tests/prune", query, ["suites", "bytes", "applied"]),
  };
}
