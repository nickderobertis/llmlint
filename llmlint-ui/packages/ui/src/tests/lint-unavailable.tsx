import type { ReactNode } from "react";
import { unavailableText } from "../shared/unavailable.ts";
import { type TestLintAnswer, useTestSuite } from "./provider.tsx";

/** Why a case's lint run, or a part of it, cannot be shown: which source holds it, or which llmlint reads it. */
export function LintUnavailable({
  answer,
  what,
}: {
  answer: Pick<TestLintAnswer<unknown>, "suite" | "unavailable" | "needs">;
  what: string;
}): ReactNode {
  const { suite, unavailable, needs } = answer;
  // Only the suite run says which source it came through.
  const source = useTestSuite(unavailable === "unreachable" ? suite : undefined);
  if (unavailable === "no-lint-run") return <p>This case ended before llmlint judged it, so it has no lint run.</p>;
  if (unavailable === "missing") return <p>The lint run’s record was removed, so its {what} is gone.</p>;
  if (unavailable === "older-llmlint") {
    return (
      <p>
        A newer llmlint recorded this lint run. Reading its {what} needs llmlint {needs ?? "of a newer version"}
        {needs ? " or later" : ""}.
      </p>
    );
  }
  return <p>{unavailableText(unavailable ?? "missing", what, source.data?.discovered_by)}</p>;
}
