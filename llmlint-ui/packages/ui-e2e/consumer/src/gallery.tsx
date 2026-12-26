// One component at a time over the served history, in a column of the width the query gives.
import "@llmlint/ui/styles.css";
import "./page.css";
import {
  createHttpSource,
  type HistoryRule,
  type HrefFor,
  LlmlintDataProvider,
  useRuleHistory,
} from "@llmlint/ui/data";
import { OutcomeStrip, RuleHistory, RuleVersions } from "@llmlint/ui/history";
import { RuleCard, RuleList, RuleSetView } from "@llmlint/ui/rules";
import { DiffView, RunList, RunView } from "@llmlint/ui/runs";
import {
  CaseList,
  CaseView,
  createHttpTestSource,
  LlmlintTestDataProvider,
  RuleExamples,
  type RuleExamplesDocument,
  RuleTestHistory,
  SuiteList,
  SuiteView,
} from "@llmlint/ui/tests";
import { type ReactNode, useState } from "react";
import { query, show } from "./page.ts";

const source = createHttpSource({ baseUrl: "/api" });
const tests = createHttpTestSource({ baseUrl: "/api" });
const id = query.get("id") ?? "";
const number = (name: string) => (query.has(name) ? Number(query.get(name)) : undefined);

function Strip(): ReactNode {
  const history = useRuleHistory({ id });
  const { data }: { data: HistoryRule | undefined } = history;
  return data ? (
    <>
      <OutcomeStrip evaluations={data.evaluations} total={data.total} />
      <RuleVersions versions={data.versions} />
    </>
  ) : null;
}

const sources = [createHttpSource({ baseUrl: "/api/first" }), source] as const;

/** One list whose provider's source is changed while it is shown. */
function Switch(): ReactNode {
  const [second, setSecond] = useState(false);
  return (
    <>
      <button type="button" onClick={() => setSecond(!second)}>
        Use the other source
      </button>
      <LlmlintDataProvider source={sources[second ? 1 : 0]}>
        <RunList controls={false} />
      </LlmlintDataProvider>
    </>
  );
}

/** Examples the journey hands the page before it loads. */
const examples = () => (window as unknown as { handed: RuleExamplesDocument }).handed;

const initialFailures = number("initial");
const full = query.get("full");
const views: Record<string, () => ReactNode> = {
  run: () => (
    <RunView
      id={id}
      {...(initialFailures === undefined ? {} : { initialFailures })}
      {...(full === null ? {} : { fullRunHref: full })}
    />
  ),
  examples: () => <RuleExamples rule={id} examples={examples()} />,
  diff: () => <DiffView run={id} />,
  runs: () => <RunList />,
  rules: () => <RuleList />,
  ruleset: () => <RuleSetView />,
  card: () => <RuleCard rule={id} />,
  history: () => <RuleHistory rule={id} />,
  switch: () => <Switch />,
  strip: () => <Strip />,
  "test-history": () => <RuleTestHistory rule={id} />,
  cases: () => <CaseList />,
  case: () => <CaseView name={id} />,
  suites: () => <SuiteList />,
  suite: () => <SuiteView id={id} />,
};

const hrefFor: HrefFor = (target) => (target.view === "run" && target.at ? undefined : `#${JSON.stringify(target)}`);
const width = number("width");
const View = views[query.get("view") ?? ""] ?? (() => "No such view");

show(
  <LlmlintDataProvider source={source} hrefFor={hrefFor}>
    <LlmlintTestDataProvider source={tests} testHrefFor={(target) => `#${JSON.stringify(target)}`}>
      <main className="column" style={width === undefined ? {} : { width }}>
        <View />
      </main>
    </LlmlintTestDataProvider>
  </LlmlintDataProvider>,
);
