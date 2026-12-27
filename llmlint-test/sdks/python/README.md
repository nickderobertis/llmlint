# llmlint-test-sdk

[llmlint-test](https://github.com/nickderobertis/llmlint/tree/main/llmlint-test)'s suite runs, cases and rule examples
as typed Python functions.

```console
pip install llmlint-test-sdk
```

```python
import asyncio

from llmlint_test_sdk import test_case, test_cases, test_conversation


async def main() -> None:
    # From a case that did not answer as expected to the transcript behind its verdict.
    wrong = await test_cases(as_expected="no", repository="github.com/acme/shop")
    for row in wrong.rows:
        case = await test_case(row.name, as_expected="no", limit=1)
        for run in case.runs:
            for judged in run.conversations:
                given = await test_conversation(run.suite, row.name, judged.index)
                transcript = given.conversation
                if transcript is None:
                    print(row.name, given.unavailable)
                else:
                    print(row.name, transcript.records or transcript.unavailable)


asyncio.run(main())
```

Each function runs the installed llmlint-test, holds its answer to the schema `llmlint-test schema` prints (and
llmlint's own documents inside it to llmlint's), and returns it as a model of `llmlint_test_sdk.documents`.

| Question | Function |
| --- | --- |
| examples from test cases | `rule_examples` |
| suite runs, one with its cases | `test_suites`, `test_suite` |
| test cases, one case | `test_cases`, `test_case` |
| every time a test judged a rule | `test_evaluations` |
| a case's lint run, by case or by `session=`; its diff; a verdict's transcript | `test_run`, `test_diff`, `test_conversation` |
| asking discovery plugins for what is new | `test_refresh` |
| space used, removing suite runs | `test_usage`, `test_prune` |

- **Options** are the command's own flags by name: `as_expected="no"` is `--as-expected no`, and one that can be repeated
  takes one value or several.
- **Settings.** `dir` names a history directory and `discovery` the plugins to answer over, as `DiscoveryPlugin` entries
  (`[]` for this machine alone); `set` takes any other setting, as `path=value`. Each wins over the environment and the
  settings files, which hold where it is left out. `refresh=True` asks the plugins for what is new first.
  `rule_examples` reads a suite, so it takes the `cwd` and `config` it is in instead.
- **A refusal** raises `LlmlintTestError`, with llmlint-test's own message and its `exit_code` (`None` where llmlint-test
  could not be run, or printed something else than its document). `rule_examples` is refused while a case has no example
  to give, naming each.
- **Which llmlint-test runs:** the `program` argument, else `LLMLINT_TEST_BIN`, else the `llmlint-test-cli` installed
  beside this package, else the one on `PATH`.
- **In a pytest file**, `import llmlint_test_sdk` and call `llmlint_test_sdk.test_cases(…)`: pytest would take an
  imported name beginning with `test_` for a test of yours.

## A rule's tests beside its history

The two tools join by rule id. With [`llmlint-sdk`](https://pypi.org/project/llmlint-sdk/) installed too, ask both with
the same one:

```python
import asyncio

from llmlint_sdk import history_rule
from llmlint_test_sdk import rule_examples, test_cases, test_evaluations

RULE = "github.com/acme/shop/llmlint.yml#money_is_exact"


async def main() -> None:
    history = await history_rule(RULE)
    tested = await test_evaluations(rule=RULE)
    cases = await test_cases(rule=RULE)
    name = history.definition.name
    examples = (await rule_examples(rule=name)).examples
    real, tests = len(history.evaluations), len(tested.evaluations)
    print(f"{name}: judged {real} times in real work, {tests} in tests")
    for row in cases.rows:
        print(f"{'as expected' if row.passed else 'not as expected'}: {row.name}")
    for example in examples:
        if example.rule_id == RULE:
            print(f"{example.verdict}: {example.subject}")


asyncio.run(main())
```
