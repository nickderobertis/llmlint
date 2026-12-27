# @llmlint/sdk

[llmlint](https://github.com/nickderobertis/llmlint)'s rules, runs and rule history as typed functions, for Node 18.17
and later.

```console
npm install @llmlint/sdk
```

```ts
import { historyConversation, historyRule, historyRules, historyRun } from "@llmlint/sdk";

// From a rule that failed to the transcript behind its verdict.
const failing = await historyRules({ outcome: "fail", repository: "github.com/acme/shop" });
for (const { definition } of failing.rows) {
  const { evaluations } = await historyRule(definition.id, { outcome: "fail", limit: 1 });
  const run = await historyRun(evaluations[0].run);
  const verdict = run.outcomes.find((outcome) => outcome.rule_id === definition.id);
  for (const index of verdict.conversations) {
    const { records, unavailable } = await historyConversation(run.id, index);
    console.log(definition.name, verdict.rationale, records ?? unavailable);
  }
}
```

Each function runs the installed llmlint, holds its answer to the schema `llmlint schema` prints, and resolves to the
typed document.

| Question | Function |
| --- | --- |
| a directory's rules | `ruleSet` |
| repositories | `historyOverview` |
| runs, one run, its diff | `historyRuns`, `historyRun`, `historyDiff` |
| a verdict's transcript | `historyConversation` |
| rules, one rule | `historyRules`, `historyRule` |
| asking discovery plugins for what is new | `historyRefresh` |
| space used, removing runs | `historyUsage`, `historyPrune` |

- **Options** are the command's own flags by name, spelled as the documents spell their members: `{ discovered_by:
  "local" }` is `--discovered-by local`, and one that can be repeated takes one value or several.
- **Settings.** `dir` names a history directory, `cwd` the directory configuration is looked for from, and `discovery`
  the plugins to answer over (`[]` for this machine alone). Each wins over the environment and the config, which hold
  where it is left out. `refresh: true` asks the plugins for what is new first.
- **A refusal** rejects with `LlmlintError`, with llmlint's own message and its `exitCode` (`null` where llmlint could
  not be run, or printed something else than its document).
- **Which llmlint runs:** the `program` option, else `LLMLINT_BIN`, else the `@llmlint/cli` installed beside this
  package, else the one on `PATH`.

## In a browser

`@llmlint/sdk/types` is the documents and options alone, with nothing to run: import component code's types from there.

```ts
import type { HistoryRun, RuleRow } from "@llmlint/sdk/types";
```
