import { type ReactNode, useCallback, useMemo } from "react";
import type { HistoryDiff } from "../data/types.ts";
import type { DiffFocus } from "../diff/file.tsx";
import { RunView } from "../runs/run-view.tsx";
import { Answered } from "../shared/parts.tsx";
import { type HrefFor, type Styled, UiSettingsProvider, useUiSettings } from "../shared/ui.tsx";
import { LintUnavailable } from "./lint-unavailable.tsx";
import { useTestDiff, useTestHref, useTestRun } from "./provider.tsx";

/** Props of {@link CaseLintRun}. */
export interface CaseLintRunProps extends Styled {
  /** The suite run's id. */
  suite: string;
  /** The case's name. */
  name: string;
  /** The line of its diff to show. */
  focus?: DiffFocus | undefined;
}

/** A case’s lint run and its diff, and where each thing in them opens. */
function useLintRun(suite: string, name: string) {
  const run = useTestRun({ suite, case: name });
  const diff = useTestDiff({ suite, case: name });
  const outer = useUiSettings().hrefFor;
  const testHref = useTestHref();
  // Its lines and conversations are llmlint-test's to open, and its rules llmlint's.
  const hrefFor = useCallback<HrefFor>(
    (target) => {
      if (target.view === "run") {
        const { at, part } = target;
        return testHref({ view: "lint-run", suite, case: name, ...(at ? { at } : {}), ...(part ? { part } : {}) });
      }
      if (target.view === "conversation") {
        const { index, rule } = target;
        return testHref({ view: "lint-conversation", suite, case: name, index, ...(rule ? { rule } : {}) });
      }
      return outer(target);
    },
    [outer, testHref, suite, name],
  );
  const document = run.data?.document;
  const answered = diff.data;
  const shown = useMemo((): HistoryDiff | undefined => {
    if (!answered || !document) return undefined;
    if (answered.document) return answered.document;
    return {
      schema_version: 1,
      run: document.id,
      diff: document.diff,
      patch: null,
      unavailable: answered.unavailable === "unreachable" ? "unreachable" : "missing",
    };
  }, [answered, document]);
  return { run, diff: { ...diff, data: shown }, hrefFor };
}

/** The lint run behind one case of a suite run, shown as any run of llmlint's is. */
export function CaseLintRun({ suite, name, focus, className }: CaseLintRunProps): ReactNode {
  const { run, diff, hrefFor } = useLintRun(suite, name);
  return (
    <Answered asked={run} what="the lint run">
      {({ document, ...answer }) =>
        document ? (
          <Answered asked={diff} what="the diff">
            {(shown) => (
              <UiSettingsProvider hrefFor={hrefFor}>
                <RunView run={document} diff={shown} focus={focus} className={className} />
              </UiSettingsProvider>
            )}
          </Answered>
        ) : (
          <LintUnavailable answer={answer} what="lint run" />
        )
      }
    </Answered>
  );
}
