import { SourceError } from "../shared/http.ts";
import type { Counts, LlmlintDataSource, RuleSet, Source } from "./types.ts";

/** No evaluation of any outcome. */
const NONE: Counts = { pass: 0, fail: 0, not_relevant: 0, skipped: 0, ignored: 0, errored: 0 };

/**
 * A data source holding one rule set and nothing else, such as `llmlint rules --all` printed. It
 * sends no request: what it does not hold, a history among it, it refuses.
 */
export function createStaticSource({ ruleSet }: { ruleSet: RuleSet }): LlmlintDataSource {
  const refused = () => Promise.reject(new SourceError("This page holds the rules alone, with no history of them"));
  return {
    ruleSet: () => ruleSet,
    rules: async (query) => {
      const words = query.search?.toLowerCase() ?? "";
      const held = ruleSet.rules.filter(
        (rule) =>
          (!query.rule || rule.id === query.rule) &&
          (!query.source || rule.source.id === query.source) &&
          `${rule.name}\n${rule.description}`.toLowerCase().includes(words),
      );
      const sources = new Map<string, { source: Source; rules: number; counts: Counts }>();
      for (const { source } of held) {
        const row = sources.get(source.id) ?? { source, rules: 0, counts: NONE };
        sources.set(source.id, { ...row, rules: row.rules + 1 });
      }
      return {
        schema_version: 1,
        discovery: [],
        sources: [...sources.values()],
        rows: held.map((definition) => ({
          definition,
          repositories: [],
          counts: NONE,
          last_evaluated: null,
          last_failed: null,
          recent: [],
        })),
        next_cursor: null,
        total: held.length,
      };
    },
    overview: refused,
    runs: refused,
    run: refused,
    diff: refused,
    rule: refused,
    usage: refused,
    conversation: refused,
  };
}
