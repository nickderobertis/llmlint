import type { ReactNode } from "react";
import type { Conversation, RuleOutcome, RuleSet, Violation } from "../data/types.ts";
import { placeText } from "../history/view.tsx";
import { sourceName } from "../rules/source.tsx";
import { counted, NOT_RECORDED } from "../shared/format.ts";
import { OutcomeWord } from "../shared/outcomes.tsx";
import { ConversationNotRecorded } from "../shared/parts.tsx";
import { cx, OwnLink, type Styled, useUiSettings } from "../shared/ui.tsx";

/** The parts of an {@link OutcomeList} a consumer can class. */
export type OutcomeListPart = "item" | "rule" | "rationale" | "links";

/** Rules to point out in a run, such as those one conversation judged. */
export interface MarkedRules {
  /** Their ids. */
  rules: readonly string[];
  /** What each is marked with, such as "Judged here". */
  label: string;
}

/** Props of {@link OutcomeList}. */
export interface OutcomeListProps extends Styled<OutcomeListPart> {
  /** The run's id. */
  run: string;
  outcomes: readonly RuleOutcome[];
  /** The rules the run ran with, which name each one's source. */
  ruleSet?: RuleSet | null | undefined;
  conversations?: readonly Conversation[] | undefined;
  marked?: MarkedRules | undefined;
  /** Shows a violation's line where the product gives it no address of its own. */
  onPlace?: ((place: { path: string; line: number }) => void) | undefined;
  /** Where a violation's line can be found where neither the product nor `onPlace` shows it. */
  placeHref?: string | undefined;
  /** Whether the run's diff holds a place, so that there is something to lead to. */
  hasPlace?: ((place: { path: string; line: number }) => boolean) | undefined;
}

/** A rule's name out of its id, for a run that recorded no more of it. */
export const nameInId = (id: string) => id.slice(id.lastIndexOf("#") + 1);

const SKIPPED: Record<NonNullable<RuleOutcome["skip_reason"]>, string> = {
  "no-files": "The change holds no file it covers.",
  "all-files-ignored": "Every file it covers is ignored.",
  "never-relevant": "Its config says never to judge it.",
};

/** Verdicts one after another: each rule's outcome, why, where, and the conversation behind it. */
export function OutcomeList({
  run,
  outcomes,
  ruleSet,
  conversations = [],
  marked,
  onPlace,
  placeHref,
  hasPlace = () => true,
  className,
  classNames,
}: OutcomeListProps): ReactNode {
  const rules = new Map(ruleSet?.rules.map((rule) => [rule.id, rule]));
  return (
    <ul className={cx("llmlint-outcome-list", className)}>
      {outcomes.map((outcome) => {
        const rule = rules.get(outcome.rule_id);
        return (
          <li key={outcome.rule_id} className={classNames?.item} data-outcome={outcome.outcome}>
            <p className="llmlint-verdict">
              <OutcomeWord outcome={outcome.outcome} />
              <strong className={cx("llmlint-code-text", classNames?.rule)}>
                <OwnLink to={{ view: "rule", rule: outcome.rule_id }}>
                  {rule?.name ?? nameInId(outcome.rule_id)}
                </OwnLink>
              </strong>
              {marked?.rules.includes(outcome.rule_id) ? <span className="llmlint-pill">{marked.label}</span> : null}
              {rule ? <span className="llmlint-quiet llmlint-verdict-source">{sourceName(rule.source)}</span> : null}
            </p>
            <Reason outcome={outcome} className={classNames?.rationale} />
            {outcome.violations.length > 0 ? (
              <ul className="llmlint-violations" aria-label="Where">
                {outcome.violations.map((violation, index) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: two violations may be alike, and their order is the judge's
                  <li key={index}>
                    <Place
                      run={run}
                      violation={violation}
                      onPlace={onPlace}
                      placeHref={placeHref}
                      hasPlace={hasPlace}
                    />{" "}
                    {violation.message ?? <span className="llmlint-quiet">{NOT_RECORDED}</span>}
                  </li>
                ))}
              </ul>
            ) : null}
            <Conversations run={run} outcome={outcome} conversations={conversations} className={classNames?.links} />
          </li>
        );
      })}
    </ul>
  );
}

/** Why a rule came out as it did, as far as that was recorded. */
export function Reason({ outcome, className }: { outcome: RuleOutcome; className?: string | undefined }): ReactNode {
  const { rationale, votes, skip_reason } = outcome;
  return (
    <p className={className}>
      {rationale ?? (skip_reason ? SKIPPED[skip_reason] : <span className="llmlint-quiet">Reason not recorded</span>)}
      {votes && votes.total > 1 ? (
        <span className="llmlint-quiet">
          {" "}
          {votes.hold} of {counted(votes.total, "judge")} found that it holds.
        </span>
      ) : null}
    </p>
  );
}

function Place({
  run,
  violation,
  onPlace,
  placeHref,
  hasPlace,
}: Pick<OutcomeListProps, "run" | "onPlace" | "placeHref"> & {
  violation: Violation;
  hasPlace: (place: { path: string; line: number }) => boolean;
}): ReactNode {
  const { hrefFor } = useUiSettings();
  const text = placeText(violation);
  const { file: path, line } = violation;
  if (path === null || line === null || !hasPlace({ path, line })) {
    return <span className="llmlint-code-text llmlint-place">{text}</span>;
  }
  const at = { view: "run", run, at: { path, line } } as const;
  if (onPlace && hrefFor(at) === undefined) {
    return (
      <button
        type="button"
        className="llmlint-link llmlint-code-text llmlint-place"
        onClick={() => onPlace({ path, line })}
      >
        {text}
      </button>
    );
  }
  return (
    <OwnLink to={hrefFor(at) ?? placeHref} className="llmlint-code-text llmlint-place">
      {text}
    </OwnLink>
  );
}

/** What leads to the conversations a rule was judged in. */
export function Conversations({
  run,
  outcome,
  conversations,
  className,
}: {
  run: string;
  outcome: RuleOutcome;
  conversations: readonly Conversation[];
  className?: string | undefined;
}): ReactNode {
  const { hrefFor } = useUiSettings();
  const { rule_id: rule, conversations: indexes } = outcome;
  const recorded = indexes.filter((index) => conversations[index]?.state === "recorded");
  if (indexes.length > 0 && recorded.length === 0) {
    return (
      <p className={className}>
        <ConversationNotRecorded />
      </p>
    );
  }
  const linked = recorded.flatMap((index) => {
    const href = hrefFor({ view: "conversation", run, index, rule });
    return href === undefined ? [] : [{ index, href }];
  });
  if (linked.length === 0) return null;
  return (
    <p className={cx("llmlint-links", className)}>
      {linked.map(({ index, href }, place) => (
        <OwnLink key={index} to={href}>
          {linked.length === 1 ? "Conversation" : `Conversation ${place + 1} of ${linked.length}`}
        </OwnLink>
      ))}
    </p>
  );
}
