# @llmlint/ui

React components for [llmlint](https://github.com/nickderobertis/llmlint)'s rules, runs and rule history,
and apart from them for llmlint-test's cases and suite runs. Take one component, the rules with their
examples, or the whole explorer, in the default look or your own.

```sh
npm install @llmlint/ui react react-dom
```

## The whole explorer

```tsx
import "@llmlint/ui/styles.css";
import { createHttpSource } from "@llmlint/ui/data";
import { LlmlintExplorer } from "@llmlint/ui/explorer";
import { createHttpTestSource, testParts } from "@llmlint/ui/tests";
import { RunConversation } from "@llmlint/ui/transcript";

const source = createHttpSource({ baseUrl: "/api" });
const tests = testParts(createHttpTestSource({ baseUrl: "/api" }));

<LlmlintExplorer
  source={source}
  tests={tests}
  renderConversation={(props) => <RunConversation {...props} />}
/>;
```

- `tests` is optional. Without it, or where llmlint-test is not installed, nothing shows a sign of it.
- `renderConversation` is optional, and only `@llmlint/ui/transcript` needs `@oneharness/ui` and its
  peers installed.
- `views` offers some of `"overview"`, `"rules"`, `"runs"`, `"cases"` and `"storage"`; all by default.
- `address` keeps the explorer's address somewhere other than the page's hash: `read`, `subscribe`
  and `href`.

## Rules with their examples, with no server

`RuleSetView`, `RuleCard` and `RuleExamples` work from two documents alone: what
`llmlint rules --all --format json` and `llmlint-test examples --format json` print.

```tsx
<LlmlintDataProvider source={createStaticSource({ ruleSet })}>
  <LlmlintTestDataProvider source={createStaticTestSource({ examples })}>
    <RuleSetView
      rules={["errors_name_next_action", "buttons_have_labels"]}
      renderRule={(rule) => (
        <GuideCard rule={rule}>
          <RuleExamples
            rule={rule.id}
            renderExample={(e) => <Slide verdict={e.verdict} words={e.at[0]?.text} reason={e.rationales[0]} />}
          />
        </GuideCard>
      )}
    />
  </LlmlintTestDataProvider>
</LlmlintDataProvider>
```

`renderExample` is given the example as its document has it, and `lines`, its lines already cut from the
patch. Without it, an example shows those lines and the reason, and opens to its whole diff.

## Entry points

| Import | Holds |
| --- | --- |
| `/data` | the data sources, `LlmlintDataProvider` and one hook per question |
| `/rules` | `RuleSetView`, `RuleList`, `RuleCard`, `SourceLink` |
| `/runs` | `RunList`, `RunView`, `OutcomeBar`, `OutcomeList`, `DiffView` |
| `/history` | `RuleHistory`, `OutcomeStrip`, `RuleVersions` |
| `/tests` | everything of llmlint-test's |
| `/transcript` | `RunConversation` |
| `/explorer` | `LlmlintExplorer` |

A component takes its document as a prop, or the id of what to ask the provider's source for. A source
of your own implements `LlmlintDataSource` or `LlmlintTestDataSource`.

In a narrow column, give `RunView` a `fullRunHref`: its diff is then one line that leads there.
`initialFailures` shows that many failures first, and `marked` points out rules, such as those one
conversation judged.

## Your look

Every colour, font, space and radius is a `--llmlint-` custom property, listed at the head of
`styles.css`; set any on an ancestor. `.dark` on an ancestor selects the dark palette. Every component
takes `className` and per-part `classNames`. The providers take `renderLink`, which draws every link, and
`hrefFor` and `testHrefFor`, which say where each thing opens. Without the stylesheet the components carry
no styling.
