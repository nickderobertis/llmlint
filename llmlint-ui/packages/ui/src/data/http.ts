import { createClient, type HttpSourceOptions } from "../shared/http.ts";
import {
  conversationCheck,
  diffCheck,
  linksCheck,
  overviewCheck,
  pruneCheck,
  ruleCheck,
  rulesCheck,
  runCheck,
  runsCheck,
  usageCheck,
} from "./checks.ts";
import type { LlmlintDataSource } from "./types.ts";

/**
 * A data source asking a live llmlint-ui server, each filter as a query parameter. Where the
 * server is still making an answer's links, the answer is given at once and again with them.
 */
export function createHttpSource(options: HttpSourceOptions): LlmlintDataSource {
  const client = createClient(options);
  return {
    overview: (query, ask) => client.get("/overview", { ...query }, overviewCheck, ask),
    runs: (query, ask) => client.get("/runs", { ...query }, runsCheck, ask),
    run: (query, ask) => client.get("/run", { ...query }, runCheck, ask),
    diff: (query, ask) => client.get("/diff", { ...query }, diffCheck, ask),
    rules: (query, ask) => client.get("/rules", { ...query }, rulesCheck, ask),
    rule: (query, ask) => client.get("/rule", { ...query }, ruleCheck, ask),
    usage: (ask) => client.get("/usage", {}, usageCheck, ask),
    conversation: (query, ask) => client.get("/conversation", { ...query }, conversationCheck, ask),
    prune: (query) => client.post("/prune", query, pruneCheck),
    links: (ask) => client.state("/links", linksCheck, ask),
  };
}
