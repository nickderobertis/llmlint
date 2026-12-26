import type { ReactNode } from "react";
import { sourceName, versionText } from "../rules/source.tsx";
import { shortCommit } from "../shared/format.ts";
import { Glyph } from "../shared/glyph.tsx";
import { ConversationNotRecorded } from "../shared/parts.tsx";
import { ExternalLink, OwnLink } from "../shared/ui.tsx";
import { useTestHref } from "./provider.tsx";
import type { CaseRun, RuleRef } from "./types.ts";

/** Whether a case answered as expected, by shape and word; one llmlint never judged says that. */
export function AsExpected({ passed, judged = true }: { passed: boolean; judged?: boolean }): ReactNode {
  const outcome = passed ? "pass" : judged ? "fail" : "errored";
  return (
    <span className="llmlint-outcome" data-outcome={outcome}>
      <Glyph shape={outcome} />
      {passed ? "As expected" : judged ? "Not as expected" : "No lint run"}
    </span>
  );
}

/** A rule a case names, with its source where that is another repository's than the case's own. */
export function CaseRule({ rule, repository }: { rule: RuleRef; repository: string | null }): ReactNode {
  const { source } = rule;
  return (
    <span className="llmlint-case-rule">
      <OwnLink to={rule.id === null ? undefined : { view: "rule", rule: rule.id }} className="llmlint-code-text">
        {rule.name}
      </OwnLink>
      {source && source.repository !== repository ? (
        <span className="llmlint-quiet">
          from {sourceName(source)}
          {source.version ? ` v${source.version}` : `, ${versionText(source)}`}
        </span>
      ) : null}
    </span>
  );
}

/** The commit a case replays. */
export function CaseCommit({ of }: { of: Pick<CaseRun, "commit" | "url" | "pull_request"> }): ReactNode {
  return (
    <span className="llmlint-nowrap">
      <ExternalLink url={of.url} className="llmlint-code-text" label={`Commit ${shortCommit(of.commit)}`}>
        {shortCommit(of.commit)}
      </ExternalLink>
      {of.pull_request === null ? null : <span className="llmlint-quiet"> from #{of.pull_request}</span>}
    </span>
  );
}

/** Why a case ended as it did, where its record says. One llmlint never judged always says that much. */
export function CaseReason({ run }: { run: Pick<CaseRun, "lint_run" | "reason"> }): ReactNode {
  if (run.lint_run !== null) return run.reason === null ? null : <p className="llmlint-case-reason">{run.reason}</p>;
  return (
    <p className="llmlint-case-reason">
      Ended before llmlint judged it{run.reason === null ? ". Why was not recorded." : `: ${run.reason}`}
    </p>
  );
}

/** What leads on from one run of a case: its lint run, and the conversations about its rules. */
export function CaseLinks({
  suite,
  name,
  run,
}: {
  suite: string;
  name: string;
  run: Pick<CaseRun, "lint_run" | "conversations" | "expectations">;
}): ReactNode {
  const hrefFor = useTestHref();
  if (run.lint_run === null) return null;
  const expected = new Set(run.expectations.map((each) => each.rule.id));
  const about = run.conversations.filter((each) => each.rules.some((rule) => expected.has(rule)));
  const recorded = about.filter((each) => each.state === "recorded");
  const linked = recorded.flatMap(({ index }) => {
    const href = hrefFor({ view: "lint-conversation", suite, case: name, index });
    return href === undefined ? [] : [{ index, href }];
  });
  return (
    <span className="llmlint-links">
      <OwnLink to={hrefFor({ view: "lint-run", suite, case: name })} label={`Lint run of ${name}`}>
        Lint run
      </OwnLink>
      {linked.map(({ index, href }, place) => (
        <OwnLink key={index} to={href} label={`Conversation ${place + 1} of ${linked.length} about ${name}`}>
          {linked.length === 1 ? "Conversation" : `Conversation ${place + 1}`}
        </OwnLink>
      ))}
      {about.length > 0 && recorded.length === 0 ? <ConversationNotRecorded /> : null}
    </span>
  );
}
