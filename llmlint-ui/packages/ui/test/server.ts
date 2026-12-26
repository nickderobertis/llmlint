import { type Asked, createAnswers, type FixtureHistory } from "@llmlint/ui-fixtures";
import type { Fetch } from "../src/shared/http.ts";

/** A `fetch` that the llmlint-ui routes answer over `history`, and what it was asked. */
export function answering(history: FixtureHistory): { fetch: Fetch; asked: Asked[] } {
  const answers = createAnswers(history);
  const asked: Asked[] = [];
  return {
    asked,
    fetch: async (input, init) => {
      const { method = "GET", body } = init ?? {};
      const request = {
        method,
        path: input.replace(/^\/api/, ""),
        body: typeof body === "string" ? JSON.parse(body) : undefined,
      };
      asked.push(request);
      const { status, headers, body: answer } = answers(request);
      return new Response(answer, { status, headers });
    },
  };
}
