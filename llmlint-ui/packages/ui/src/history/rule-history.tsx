import { type ReactNode, useState } from "react";
import { useRuleHistory, useRules } from "../data/provider.tsx";
import type { Evaluation, HistoryRule, Outcome } from "../data/types.ts";
import { ChangeFacts } from "../runs/change.tsx";
import { SourceChoice, SourceNotices } from "../shared/discovery.tsx";
import { OUTCOME_TEXT, OUTCOMES } from "../shared/outcomes.tsx";
import { Asked, Choice, type Dates, DatesChoice, RepositoryChoice, sinceOf } from "../shared/parts.tsx";
import { OwnLink, type Styled } from "../shared/ui.tsx";
import { type HistoryPart, type HistoryRow, HistoryView } from "./view.tsx";

/** Props of {@link RuleHistory}. */
export interface RuleHistoryProps extends Styled<HistoryPart> {
  /** The rule's id, asked of the provider's source, whose controls narrow it and reach older dates. */
  rule?: string;
  /** Its history, for a product that already holds it. */
  history?: HistoryRule;
}

/** Every outcome, or one, to narrow a history to. */
export function OutcomeChoice({
  value,
  onChange,
}: {
  value: Outcome | "";
  onChange: (outcome: Outcome | "") => void;
}): ReactNode {
  return (
    <Choice
      label="Outcome"
      value={value}
      options={[
        { value: "", text: "Every outcome" },
        ...OUTCOMES.map((outcome) => ({ value: outcome, text: OUTCOME_TEXT[outcome] })),
      ]}
      onChange={onChange}
    />
  );
}

/** When a rule was judged, where, on what diff, how it came out and why. */
export function RuleHistory({ rule, history, ...styled }: RuleHistoryProps): ReactNode {
  if (history) {
    return (
      <HistoryView
        label="History"
        rows={history.evaluations.map(rowOf)}
        counts={history.counts}
        versions={history.versions}
        total={history.total}
        list={undefined}
        notices={<SourceNotices discovery={history.discovery} of="llmlint’s runs" />}
        {...styled}
      />
    );
  }
  if (rule === undefined) throw new Error("RuleHistory needs the id of a rule, or its history");
  return <AskedHistory rule={rule} {...styled} />;
}

function rowOf(evaluation: Evaluation): HistoryRow {
  const { run, timestamp, repository, outcome, rationale, violations, definition_digest } = evaluation;
  return {
    key: run,
    timestamp,
    repository,
    outcome,
    rationale,
    violations,
    definition_digest,
    judged: <ChangeFacts diff={evaluation.diff} run={run} />,
    opens: <OwnLink to={{ view: "run", run }}>Run</OwnLink>,
  };
}

/** A rule’s history as a person narrows it, and the repositories it was judged in. */
function useNarrowedHistory(rule: string) {
  const [repository, setRepository] = useState("");
  const [outcome, setOutcome] = useState<Outcome | "">("");
  const [source, setSource] = useState("");
  // The dates' start is fixed when they are chosen, so a redraw asks nothing anew.
  const [dates, setDates] = useState<{ dates: Dates; since: string | undefined }>({ dates: "90", since: undefined });
  const asked = useRuleHistory({
    id: rule,
    ...(repository ? { repository } : {}),
    ...(outcome ? { outcome } : {}),
    ...(source ? { discovered_by: source } : {}),
    ...(dates.since ? { since: dates.since } : {}),
  });
  const known = useRules({ rule, limit: 1 });
  return { repository, setRepository, outcome, setOutcome, source, setSource, dates, setDates, asked, known };
}

function AskedHistory({ rule, ...styled }: { rule: string } & Styled<HistoryPart>): ReactNode {
  const { repository, setRepository, outcome, setOutcome, source, setSource, dates, setDates, asked, known } =
    useNarrowedHistory(rule);
  const { data } = asked;
  return (
    <>
      {!data || asked.error ? <Asked asked={asked} what="the history" /> : null}
      {data ? (
        <HistoryView
          label="History"
          rows={asked.pages.flatMap((page) => page.evaluations.map(rowOf))}
          counts={data.counts}
          versions={data.versions}
          total={data.total}
          list={asked}
          controls={
            <>
              <RepositoryChoice
                repositories={known.data?.rows[0]?.repositories ?? []}
                asked={known}
                value={repository}
                onChange={setRepository}
              />
              <OutcomeChoice value={outcome} onChange={setOutcome} />
              <SourceChoice discovery={data.discovery} value={source} onChange={setSource} />
              <DatesChoice value={dates.dates} onChange={(next) => setDates({ dates: next, since: sinceOf(next) })} />
            </>
          }
          notices={<SourceNotices discovery={data.discovery} of="llmlint’s runs" />}
          {...styled}
        />
      ) : null}
    </>
  );
}
