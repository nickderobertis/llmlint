import { createClient, type HttpSourceOptions } from "../shared/http.ts";
import { documentCheck, linksCheck } from "./checks.ts";
import type { LlmlintDataSource } from "./types.ts";

/**
 * A data source asking a live llmlint-ui server, each filter as a query parameter. Where the
 * server is still making an answer's links, the answer is given at once and again with them.
 */
export function createHttpSource(options: HttpSourceOptions): LlmlintDataSource {
  const client = createClient(options);
  return {
    overview: (query, ask) => client.get("/overview", { ...query }, documentCheck("history-overview"), ask),
    runs: (query, ask) => client.get("/runs", { ...query }, documentCheck("history-list"), ask),
    run: (query, ask) => client.get("/run", { ...query }, documentCheck("history-run"), ask),
    diff: (query, ask) => client.get("/diff", { ...query }, documentCheck("history-diff"), ask),
    rules: (query, ask) => client.get("/rules", { ...query }, documentCheck("history-rules"), ask),
    rule: (query, ask) => client.get("/rule", { ...query }, documentCheck("history-rule"), ask),
    usage: (ask) => client.get("/usage", {}, documentCheck("history-usage"), ask),
    conversation: (query, ask) => client.get("/conversation", { ...query }, documentCheck("history-conversation"), ask),
    prune: (query) => client.post("/prune", query, documentCheck("history-prune")),
    links: (ask) => client.state("/links", linksCheck, ask),
  };
}
