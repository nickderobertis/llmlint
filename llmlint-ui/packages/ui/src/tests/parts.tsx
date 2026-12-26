import { type ReactNode, useCallback } from "react";
import type { PartsAddress, RenderConversation, TestParts } from "../explorer/parts.ts";
import { wholeNumber } from "../shared/check.ts";
import { useWidth } from "../shared/measure.ts";
import { Answered, Asked } from "../shared/parts.tsx";
import { type HrefFor, OwnLink, type RenderLink, useUiSettings } from "../shared/ui.tsx";
import { CaseList } from "./case-list.tsx";
import { CaseView } from "./case-view.tsx";
import { CaseLintRun } from "./lint-run.tsx";
import { LintUnavailable } from "./lint-unavailable.tsx";
import {
  LlmlintTestDataProvider,
  type TestHrefFor,
  useLlmlintTestRefresh,
  useTestAvailability,
  useTestConversation,
  useTestHref,
  useTestSuite,
  useTestSuites,
} from "./provider.tsx";
import { RuleCases } from "./rule-cases.tsx";
import { RuleTestHistory } from "./rule-test-history.tsx";
import { TestStorage } from "./storage.tsx";
import { SuiteList } from "./suite-list.tsx";
import { SuiteView } from "./suite-view.tsx";
import type { LlmlintTestDataSource } from "./types.ts";

/** Everything of llmlint-test's for `LlmlintExplorer`, over `source`. Make it once, outside a render. */
export function testParts(source: LlmlintTestDataSource): TestParts {
  function PartsProvider({
    children,
    addressOf,
    conversations,
    hrefFor,
    renderLink,
  }: {
    children?: ReactNode;
    addressOf: ((path: readonly string[], parameters?: Record<string, string>) => string) | undefined;
    conversations: boolean;
    hrefFor: HrefFor;
    renderLink?: RenderLink | undefined;
  }): ReactNode {
    const testHrefFor = useCallback<TestHrefFor>(
      (target) =>
        target.view === "lint-conversation" && !conversations ? undefined : addressOf?.(...addressFor(target)),
      [addressOf, conversations],
    );
    return (
      <LlmlintTestDataProvider source={source} testHrefFor={testHrefFor} hrefFor={hrefFor} renderLink={renderLink}>
        {children}
      </LlmlintTestDataProvider>
    );
  }
  return {
    words: { tab: "Test cases", ruleSwitch: "Test runs" },
    Provider: PartsProvider,
    usePresence: () => {
      const { data, error } = useTestAvailability();
      // A server that cannot say is one with nothing of llmlint-test's to show.
      return data?.state ?? (error ? "absent" : "waiting");
    },
    useRefresh: useLlmlintTestRefresh,
    View: TestsView,
    RuleExtra: ({ rule }) => <RuleCases rule={rule.id} files={rule.files} />,
    RuleHistory: ({ rule }) => <RuleTestHistory rule={rule} />,
    Storage: () => <TestStorage />,
  };
}

/** Stands for a repository nobody recorded, which no repository's name can be. */
const NO_REPOSITORY = "-";

/** The segments and parameters each target's address has. */
function addressFor(target: Parameters<TestHrefFor>[0]): [string[], Record<string, string>?] {
  switch (target.view) {
    case "cases":
      return [[]];
    case "case":
      return [["case", target.repository ?? NO_REPOSITORY, target.name]];
    case "suites":
      return [["suites"]];
    case "suite":
      return [["suites", target.suite]];
    case "lint-run": {
      const { at, part } = target;
      return [
        ["suites", target.suite, target.case],
        { ...(at ? { file: at.path, line: String(at.line) } : {}), ...(part ? { part } : {}) },
      ];
    }
    case "lint-conversation":
      return [
        ["suites", target.suite, target.case, String(target.index)],
        target.rule === undefined ? {} : { rule: target.rule },
      ];
  }
}

/** The view of test cases and of suite runs, a switch apart. */
function TestsView({
  address,
  renderConversation,
}: {
  address: PartsAddress;
  renderConversation?: RenderConversation | undefined;
}): ReactNode {
  const presence = useTestAvailability();
  const hrefFor = useTestHref();
  const { path, parameters } = address;
  const [page, first, second, third] = path;
  if (presence.data?.state === "unreadable") {
    const { version, needs } = presence.data;
    return (
      <p>
        llmlint-test {version ?? "of an unknown version"} is installed, and this page cannot read its documents.
        {needs ? ` It reads those of llmlint-test ${needs} or later.` : ""}
      </p>
    );
  }
  const suites = page === "suites";
  const file = parameters.get("file");
  const line = wholeNumber(parameters.get("line"), 1);
  const conversation = wholeNumber(third, 0);
  const focus = file && line ? { path: file, line } : undefined;
  return (
    <>
      <nav className="llmlint-switch" aria-label="Cases or suite runs">
        <SwitchLink to={hrefFor({ view: "cases" })} on={!suites}>
          Cases
        </SwitchLink>
        <SwitchLink to={hrefFor({ view: "suites" })} on={suites}>
          Suite runs
        </SwitchLink>
      </nav>
      {suites && first && second !== undefined ? (
        conversation === undefined || !renderConversation ? (
          <>
            <CaseTrail suite={first} name={second} />
            <CaseLintRun suite={first} name={second} focus={focus} />
          </>
        ) : (
          <CaseConversationView suite={first} name={second} index={conversation} render={renderConversation} />
        )
      ) : suites ? (
        <SuiteRuns selected={first} />
      ) : page === "case" && first !== undefined && second !== undefined ? (
        <>
          <h2 className="llmlint-code-text">{second}</h2>
          <CaseView name={second} repository={first === NO_REPOSITORY ? null : first} />
        </>
      ) : (
        <CaseList />
      )}
    </>
  );
}

function SwitchLink({ to, on, children }: { to: string | undefined; on: boolean; children: string }): ReactNode {
  const { renderLink } = useUiSettings();
  return renderLink({
    href: to ?? "",
    children,
    className: "llmlint-switch-item",
    "aria-current": on ? "page" : undefined,
  });
}

/** Where a lint run stands: the case it is of, and the suite run that made it. */
function CaseTrail({ suite, name }: { suite: string; name: string }): ReactNode {
  const hrefFor = useTestHref();
  const asked = useTestSuite(suite);
  const { data } = asked;
  return (
    <>
      <p className="llmlint-trail">
        <span>
          Lint run of{" "}
          <OwnLink
            to={data && hrefFor({ view: "case", repository: data.repository, name })}
            className="llmlint-code-text"
          >
            {name}
          </OwnLink>
        </span>
        <OwnLink to={hrefFor({ view: "suite", suite })}>Its suite run</OwnLink>
      </p>
      {asked.error ? <Asked asked={asked} what="the suite run" /> : null}
    </>
  );
}

/** A suite run stands beside the list of them from this width up. */
const BESIDE = 860;

/** The suite run to show, and whether the width holds it beside the list: there the newest stands open until another is chosen. */
function useSuiteChoice(selected: string | undefined) {
  const [root, width] = useWidth<HTMLDivElement>();
  const beside = width !== undefined && width >= BESIDE;
  const list = useTestSuites({});
  const shown = selected ?? (beside ? list.data?.rows[0]?.id : undefined);
  return { root, beside, shown, discovery: list.data?.discovery };
}

/** The suite runs with the chosen one beside them, or in a narrow width one or the other. */
function SuiteRuns({ selected }: { selected: string | undefined }): ReactNode {
  const { root, beside, shown, discovery } = useSuiteChoice(selected);
  const hrefFor = useTestHref();
  return (
    <div ref={root} className="llmlint-suite-runs" data-beside={beside ? "" : undefined}>
      {beside || selected === undefined ? <SuiteList selected={shown} /> : null}
      {shown === undefined ? null : (
        <div>
          {beside ? null : (
            <p>
              <OwnLink to={hrefFor({ view: "suites" })}>← Suite runs</OwnLink>
            </p>
          )}
          <SuiteView id={shown} discovery={discovery} />
        </div>
      )}
    </div>
  );
}

function CaseConversationView({
  suite,
  name,
  index,
  render,
}: {
  suite: string;
  name: string;
  index: number;
  render: RenderConversation;
}): ReactNode {
  const asked = useTestConversation({ suite, case: name, index });
  const hrefFor = useTestHref();
  const source = useTestSuite(asked.data?.document?.unavailable === "unreachable" ? suite : undefined);
  return (
    <>
      <p className="llmlint-trail">
        <OwnLink to={hrefFor({ view: "lint-run", suite, case: name })}>← Lint run of {name}</OwnLink>
      </p>
      <Answered asked={asked} what="the conversation">
        {(answer) =>
          answer.document ? (
            render({ conversation: answer.document, source: source.data?.discovered_by })
          ) : (
            <LintUnavailable answer={answer} what="conversation" />
          )
        }
      </Answered>
    </>
  );
}
