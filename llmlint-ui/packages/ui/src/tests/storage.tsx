import type { ReactNode } from "react";
import { formatBytes } from "../shared/format.ts";
import { Answered } from "../shared/parts.tsx";
import { StoragePanel, type StoragePart } from "../shared/storage.tsx";
import type { Styled } from "../shared/ui.tsx";
import { useLlmlintTestRefresh, useTestPrune, useTestUsage } from "./provider.tsx";

/** The space llmlint-test's history takes, by repository, and the removal of its old suite runs alone. */
export function TestStorage(styled: Styled<StoragePart>): ReactNode {
  const usage = useTestUsage();
  const prune = useTestPrune();
  const refresh = useLlmlintTestRefresh();
  return (
    <Answered asked={usage} what="llmlint-test’s storage">
      {(data) => (
        <StoragePanel
          tool="llmlint-test"
          noun="suite run"
          loses="Their results, lint runs and diffs cannot be brought back. Conversations stay in oneharness."
          facts={{
            bytes: data.bytes,
            runs: data.suites,
            part: `${formatBytes(data.lint_bytes)} of it lint runs`,
            oldest: data.oldest,
            repositories: data.repositories.map(({ suites, ...row }) => ({ ...row, runs: suites })),
            discovered: data.discovered,
          }}
          remove={
            prune &&
            (async (query) => {
              const { suites, bytes } = await prune(query);
              return { runs: suites, bytes };
            })
          }
          onRemoved={refresh}
          {...styled}
        />
      )}
    </Answered>
  );
}
