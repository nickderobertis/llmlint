import type { ReactNode } from "react";
import type { DiffFacts } from "../data/types.ts";
import { filesText } from "../diff/file.tsx";
import { shortCommit } from "../shared/format.ts";
import { ExternalLink, OwnLink } from "../shared/ui.tsx";

/** The commit a run judged, linked to where a person can read it. */
export function Commit({ diff }: { diff: DiffFacts }): ReactNode {
  if (diff.head) {
    return (
      <ExternalLink url={diff.head_url} className="llmlint-code-text" label={`Commit ${shortCommit(diff.head)}`}>
        {shortCommit(diff.head)}
      </ExternalLink>
    );
  }
  if (!diff.base) return <span className="llmlint-quiet">Commit not recorded</span>;
  return (
    <span>
      Working tree on{" "}
      <ExternalLink url={diff.base_url} className="llmlint-code-text" label={`Commit ${shortCommit(diff.base)}`}>
        {shortCommit(diff.base)}
      </ExternalLink>
    </span>
  );
}

const NO_DIFF = { full: "Whole files", "outcomes-only": "Not recorded", unknown: "No diff" };

/** What a run judged, in one line: its commit, and its files and line counts, which lead to its diff. */
export function ChangeFacts({
  diff,
  run,
  recorded,
}: {
  diff: DiffFacts | null;
  run: string;
  /** How much of the run was recorded, which says what no diff means; unsaid where not known. */
  recorded?: "full" | "outcomes-only";
}): ReactNode {
  if (!diff) {
    return <span className="llmlint-quiet">{NO_DIFF[recorded ?? "unknown"]}</span>;
  }
  return (
    <span className="llmlint-change">
      <Commit diff={diff} />{" "}
      <OwnLink to={{ view: "run", run, part: "diff" }} className="llmlint-nowrap">
        {filesText(diff.files)}
      </OwnLink>
    </span>
  );
}
