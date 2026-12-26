import { SourceError } from "../shared/http.ts";
import type { LlmlintTestDataSource, RuleExamplesDocument } from "./types.ts";

/**
 * A test data source holding rules' examples and nothing else, as `llmlint-test examples --format
 * json` printed them. It sends no request, and has no llmlint-test to ask: a history it refuses.
 */
export function createStaticTestSource({ examples }: { examples: RuleExamplesDocument }): LlmlintTestDataSource {
  const refused = () => Promise.reject(new SourceError("This page holds examples alone, with no history of tests"));
  return {
    examples: () => examples,
    availability: async () => ({ state: "absent", version: null, needs: null }),
    suites: refused,
    suite: refused,
    cases: refused,
    case: refused,
    evaluations: refused,
    run: refused,
    diff: refused,
    conversation: refused,
    usage: refused,
  };
}
