# llmlint-sdk

[llmlint](https://github.com/nickderobertis/llmlint)'s rules, runs and rule history as typed Python functions.

```console
pip install llmlint-sdk
```

```python
import asyncio

from llmlint_sdk import history_conversation, history_rule, history_rules, history_run


async def main() -> None:
    # From a rule that failed to the transcript behind its verdict.
    failing = await history_rules(outcome="fail", repository="github.com/acme/shop")
    for row in failing.rows:
        rule = await history_rule(row.definition.id, outcome="fail", limit=1)
        run = await history_run(rule.evaluations[0].run)
        verdict = next(each for each in run.outcomes if each.rule_id == row.definition.id)
        for index in verdict.conversations:
            conversation = await history_conversation(run.id, index)
            print(
                row.definition.name,
                verdict.rationale,
                conversation.records or conversation.unavailable,
            )


asyncio.run(main())
```

Each function runs the installed llmlint, holds its answer to the schema `llmlint schema` prints, and returns it as a
model of `llmlint_sdk.documents`.

| Question | Function |
| --- | --- |
| a directory's rules | `rule_set` |
| repositories | `history_overview` |
| runs, one run, its diff | `history_runs`, `history_run`, `history_diff` |
| a verdict's transcript | `history_conversation` |
| rules, one rule | `history_rules`, `history_rule` |
| asking discovery plugins for what is new | `history_refresh` |
| space used, removing runs | `history_usage`, `history_prune` |

- **Options** are the command's own flags by name: `discovered_by="local"` is `--discovered-by local`, and one that can
  be repeated takes one value or several.
- **Settings.** `dir` names a history directory, `cwd` the directory configuration is looked for from, and `discovery`
  the plugins to answer over, as `DiscoveryPlugin` entries (`[]` for this machine alone). Each wins over the environment
  and the config, which hold where it is left out. `refresh=True` asks the plugins for what is new first.
- **A refusal** raises `LlmlintError`, with llmlint's own message and its `exit_code` (`None` where llmlint could not be
  run, or printed something else than its document).
- **Which llmlint runs:** the `program` argument, else `LLMLINT_BIN`, else the `llmlint-cli` installed beside this
  package, else the one on `PATH`.
