import { createClient, type HttpSourceOptions } from "../shared/http.ts";
import type { Links, LlmlintDataSource } from "./types.ts";

const text = (value: unknown) => (typeof value === "string" ? value : null);

/**
 * A data source asking a live llmlint-ui server, each filter as a query parameter. Where the
 * server is still making an answer's links, the answer is given at once and again with them.
 */
export function createHttpSource(options: HttpSourceOptions): LlmlintDataSource {
  const client = createClient(options);
  return {
    overview: (query, ask) => client.get("/overview", { ...query }, ["discovery", "repositories", "totals"], ask),
    runs: (query, ask) => client.get("/runs", { ...query }, ["discovery", "rows", "next_cursor"], ask),
    run: (query, ask) => client.get("/run", { ...query }, ["id", "counts", "outcomes"], ask),
    diff: (query, ask) => client.get("/diff", { ...query }, ["run", "diff", "patch"], ask),
    rules: (query, ask) => client.get("/rules", { ...query }, ["discovery", "sources", "rows"], ask),
    rule: (query, ask) => client.get("/rule", { ...query }, ["definition", "versions", "evaluations"], ask),
    usage: (ask) => client.get("/usage", {}, ["bytes", "repositories", "discovered"], ask),
    conversation: (query, ask) => client.get("/conversation", { ...query }, ["conversation", "records"], ask),
    prune: (query) => client.post("/prune", query, ["runs", "bytes", "applied"]),
    links: async (ask) => {
      const { state, reason, found, needs } = await client.state("/links", ask);
      const known: Links["state"] = state === "ready" || state === "pending" ? state : "unavailable";
      return { state: known, reason: text(reason), found: text(found), needs: text(needs) };
    },
  };
}
