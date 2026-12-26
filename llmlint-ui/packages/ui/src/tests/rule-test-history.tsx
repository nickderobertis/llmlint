import { type ReactNode, useState } from "react";
import type { Outcome } from "../data/types.ts";
import { OutcomeChoice } from "../history/rule-history.tsx";
import { type HistoryPart, type HistoryRow, HistoryView } from "../history/view.tsx";
import { SourceChoice, SourceNotices } from "../shared/discovery.tsx";
import { counted } from "../shared/format.ts";
import { Asked, type Dates, DatesChoice, RepositoryChoice, sinceOf } from "../shared/parts.tsx";
import { OwnLink, type Styled } from "../shared/ui.tsx";
import { type TestHrefFor, useTestEvaluations, useTestHref } from "./provider.tsx";
import type { TestEvaluation, TestEvaluations } from "./types.ts";
import { CaseCommit } from "./words.tsx";

/** Props of {@link RuleTestHistory}. */
export interface RuleTestHistoryProps extends Styled<HistoryPart> {
  /** The rule's id, asked of the provider's source, whose controls narrow it and reach older dates. */
  rule?: string;
  /** Its evaluations, for a product that already holds them. */
  evaluations?: TestEvaluations;
}

const LABEL = "Test runs of this rule";
const OF = "llmlint-test’s suite runs";

/** Every time a test judged a rule, in the form its real history has and never among it. */
export function RuleTestHistory({ rule, evaluations, ...styled }: RuleTestHistoryProps): ReactNode {
  const hrefFor = useTestHref();
  if (evaluations) {
    return (
      <HistoryView
        label={LABEL}
        rows={evaluations.evaluations.map((each) => rowOf(each, hrefFor))}
        counts={evaluations.counts}
        versions={evaluations.versions}
        total={evaluations.total}
        list={undefined}
        notices={<SourceNotices discovery={evaluations.discovery} of={OF} />}
        {...styled}
      />
    );
  }
  if (rule === undefined) throw new Error("RuleTestHistory needs the id of a rule, or its evaluations");
  return <AskedHistory rule={rule} {...styled} />;
}

function rowOf(evaluation: TestEvaluation, hrefFor: TestHrefFor): HistoryRow {
  const { suite, case: name, timestamp, repository, outcome, rationale, violations, definition_digest } = evaluation;
  return {
    key: `${suite} ${name}`,
    timestamp,
    repository,
    outcome,
    rationale,
    violations,
    definition_digest,
    judged: (
      <span className="llmlint-change">
        <CaseCommit of={{ commit: evaluation.commit, url: evaluation.url, pull_request: null }} />{" "}
        <span className="llmlint-nowrap">{counted(evaluation.files.length, "file")}</span>{" "}
        <OwnLink to={hrefFor({ view: "case", repository, name })} className="llmlint-code-text">
          {name}
        </OwnLink>
      </span>
    ),
    opens: (
      <OwnLink to={hrefFor({ view: "lint-run", suite, case: name })} label={`Lint run of ${name}`}>
        Run
      </OwnLink>
    ),
  };
}

/** Every time a test judged a rule, as a person narrows it. */
function useNarrowedEvaluations(rule: string) {
  const [repository, setRepository] = useState("");
  const [outcome, setOutcome] = useState<Outcome | "">("");
  const [source, setSource] = useState("");
  const [dates, setDates] = useState<{ dates: Dates; since: string | undefined }>({ dates: "90", since: undefined });
  const asked = useTestEvaluations({
    rule,
    ...(repository ? { repository } : {}),
    ...(outcome ? { outcome } : {}),
    ...(source ? { discovered_by: source } : {}),
    ...(dates.since ? { since: dates.since } : {}),
  });
  return { repository, setRepository, outcome, setOutcome, source, setSource, dates, setDates, asked };
}

function AskedHistory({ rule, ...styled }: { rule: string } & Styled<HistoryPart>): ReactNode {
  const hrefFor = useTestHref();
  const { repository, setRepository, outcome, setOutcome, source, setSource, dates, setDates, asked } =
    useNarrowedEvaluations(rule);
  const { data } = asked;
  const evaluations = asked.pages.flatMap((page) => page.evaluations);
  return (
    <>
      {!data || asked.error ? <Asked asked={asked} what="the test runs" /> : null}
      {data ? (
        <HistoryView
          label={LABEL}
          rows={evaluations.map((each) => rowOf(each, hrefFor))}
          counts={data.counts}
          versions={data.versions}
          total={data.total}
          list={asked}
          controls={
            <>
              <RepositoryChoice
                repositories={evaluations.map((each) => each.repository)}
                value={repository}
                onChange={setRepository}
              />
              <OutcomeChoice value={outcome} onChange={setOutcome} />
              <SourceChoice discovery={data.discovery} value={source} onChange={setSource} />
              <DatesChoice value={dates.dates} onChange={(next) => setDates({ dates: next, since: sinceOf(next) })} />
            </>
          }
          notices={<SourceNotices discovery={data.discovery} of={OF} />}
          {...styled}
        />
      ) : null}
    </>
  );
}
