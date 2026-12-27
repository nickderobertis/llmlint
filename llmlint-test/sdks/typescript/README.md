# @llmlint/test-sdk

[llmlint-test](https://github.com/nickderobertis/llmlint/tree/main/llmlint-test)'s suite runs, cases and rule examples
as typed functions, for Node 18 and later.

```console
npm install @llmlint/test-sdk
```

```ts
import { testCase, testCases, testConversation } from "@llmlint/test-sdk";

// From a case that did not answer as expected to the transcript behind its verdict.
const wrong = await testCases({ as_expected: "no", repository: "github.com/acme/shop" });
for (const { name } of wrong.rows) {
  const { runs } = await testCase(name, { as_expected: "no", limit: 1 });
  for (const { suite, conversations } of runs) {
    for (const { index } of conversations) {
      const { conversation, unavailable } = await testConversation(suite, name, index);
      console.log(name, conversation?.records ?? conversation?.unavailable ?? unavailable);
    }
  }
}
```

Each function runs the installed llmlint-test, holds its answer to the schema `llmlint-test schema` prints (and
llmlint's own documents inside it to llmlint's), and resolves to the typed document.

| Question | Function |
| --- | --- |
| examples from test cases | `ruleExamples` |
| suite runs, one with its cases | `testSuites`, `testSuite` |
| test cases, one case | `testCases`, `testCase` |
| every time a test judged a rule | `testEvaluations` |
| a case's lint run, by case or by `{ session }`; its diff; a verdict's transcript | `testRun`, `testDiff`, `testConversation` |
| asking discovery plugins for what is new | `testRefresh` |
| space used, removing suite runs | `testUsage`, `testPrune` |

- **Options** are the command's own flags by name, spelled as the documents spell their members: `{ as_expected: "no" }`
  is `--as-expected no`, and one that can be repeated takes one value or several.
- **Settings.** `dir` names a history directory and `discovery` the plugins to answer over (`[]` for this machine
  alone); `set` takes any other setting, as `path=value`. Each wins over the environment and the settings files, which
  hold where it is left out. `refresh: true` asks the plugins for what is new first. `ruleExamples` reads a suite, so it
  takes the `cwd` and `config` it is in instead.
- **A refusal** rejects with `LlmlintTestError`, with llmlint-test's own message and its `exitCode` (`null` where
  llmlint-test could not be run, or printed something else than its document). `ruleExamples` is refused while a case has
  no example to give, naming each.
- **Which llmlint-test runs:** the `program` option, else `LLMLINT_TEST_BIN`, else the `@llmlint/test` installed beside
  this package, else the one on `PATH`.

## A rule's tests beside its history

The two tools join by rule id. With [`@llmlint/sdk`](https://www.npmjs.com/package/@llmlint/sdk) installed too, ask both
with the same one:

```ts
import { historyRule } from "@llmlint/sdk";
import { ruleExamples, testCases, testEvaluations } from "@llmlint/test-sdk";

const id = "github.com/acme/shop/llmlint.yml#money_is_exact";
const { definition, evaluations } = await historyRule(id);
const tested = await testEvaluations({ rule: id });
const cases = await testCases({ rule: id });
const { examples } = await ruleExamples({ rule: definition.name });
console.log(`${definition.name}: judged ${evaluations.length} times in real work, ${tested.evaluations.length} in tests`);
for (const { name, passed } of cases.rows) console.log(`${passed ? "as expected" : "not as expected"}: ${name}`);
for (const example of examples.filter(({ rule_id }) => rule_id === id)) console.log(`${example.verdict}: ${example.subject}`);
```

## In a browser

`@llmlint/test-sdk/types` is the documents and options alone, with nothing to run: import component code's types from
there.

```ts
import type { CaseRow, RuleExamples } from "@llmlint/test-sdk/types";
```
