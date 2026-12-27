# llmlint-ui

One page over everything [llmlint](https://github.com/nickderobertis/llmlint) has judged on
your machine: every rule and where it is defined, every run with its diff, the
conversation behind each verdict, and how each rule has fared over time, across all your
repositories.

```sh
pip install llmlint-ui-cli
llmlint-ui serve
```

It prints an address, such as `http://127.0.0.1:8474/`; open it. There is nothing to
configure: it reads the history llmlint already keeps. It is served to your own machine
alone, starts nothing of yours but the programs named below, and looks for new runs when
you open a page, return to it or press Refresh.

With links to your code host: the wheel brings
[onevcs](https://github.com/nickderobertis/onevcs), which makes them.

**With your test cases.** Where
[llmlint-test](https://github.com/nickderobertis/llmlint/tree/main/llmlint-test) 0.2.4 or
later is installed too, the page also shows the cases that test each rule, and every suite
run:

```sh
pip install llmlint-test-cli
```

Without it nothing on the page mentions it.

Other ways to install: `cargo install llmlint-ui` builds the same program. It makes links
where an `onevcs` 0.80.0 or later is on `PATH`.

## Options of `llmlint-ui serve`

Each flag stands above its variable, and that above the user-level settings.

| Flag | Variable | Without either |
| --- | --- | --- |
| `--bind ADDRESS` | `LLMLINT_UI_BIND` | `127.0.0.1:8474`; port 0 takes a free one |
| `--dir DIR` | `LLMLINT_HISTORY_DIR` | `history.dir` of `~/.llmlint.yml`, else where llmlint records |
| `--discovery JSON`, `--no-discovery` | `LLMLINT_HISTORY_DISCOVERY` | the plugins `~/.llmlint.yml` registers |
| `--llmlint-test PATH`, `--no-llmlint-test` | `LLMLINT_UI_LLMLINT_TEST` | the `llmlint-test` on `PATH` |
| `--llmlint-test-set PATH=VALUE` | llmlint-test's own | as `llmlint-test history` resolves them |
| `--onevcs PATH` | `LLMLINT_UI_ONEVCS` | the one beside the program, else on `PATH` |

It runs until it is interrupted and then exits 0. It exits 2, saying why on standard error,
where an option, a setting or the address cannot be used.

A request is answered only under the address served, and a page of another site can have
nothing removed. Runs that came through a discovery plugin are only read: the Storage page
removes this machine's own, after showing what would go.

## Mount the API in your own server

The `llmlint-ui` crate is a library too. Its router answers under any path of an
[axum](https://docs.rs/axum) server:

```rust
use llmlint_ui::LlmlintApi;

# fn mount() -> Result<axum::Router, llmlint_ui::ApiError> {
let api = LlmlintApi::builder().build()?;
let app = axum::Router::new().nest("/quality/llmlint", api.router());
# Ok(app)
# }
```

The builder takes what the flags do: `directory`, `discovery`, `onevcs` and `tests`. It
also takes `links`, to make links yourself, and `removal(true)`, without which both prune
routes only count. Put the router behind whatever guards the rest of your server: it checks
no user. Call `llmlint_ui::end_programs()` before your server ends, so that no program it
started outlives it.

Every route has a method of the same name, and `api.session(id)` gives the run a judge's
oneharness session belongs to, and the test case where a test made it.

| Route | Answers, as the command of that name prints it |
| --- | --- |
| `GET /overview`, `/runs`, `/rules`, `/usage` | `llmlint history …` |
| `GET /run?id`, `/rule?id`, `/diff?run`, `/conversation?run&index` | the same, of one |
| `POST /prune` `{before?, keep?, repository?, apply}` | `llmlint history prune` |
| `GET /links` | whether links can be made, and which onevcs is needed where not |
| `GET /tests` | whether llmlint-test is there: `available`, `absent` or `unreadable` |
| `GET /tests/suites`, `/tests/suite?id`, `/tests/cases`, `/tests/case?name&repository` | `llmlint-test history …` |
| `GET /tests/evaluations?rule`, `/tests/usage`, `POST /tests/prune` | the same |
| `GET /tests/run`, `/tests/diff`, `/tests/conversation`, each `?suite&case` (and `&index`) | the lint run behind a case |

Each route takes its command's filters as parameters, with `_` for `-`
(`discovered_by`, `as_expected`), and repeats one to mean any of them. An error is
`{"error": {"code", "message"}}`. Rows never wait for links: the `Llmlint-Links` header
says `ready`, `pending` (ask again in a moment) or `unavailable`.

A test's conversation is read through llmlint-test, with the oneharness your server's
`LLMLINT_ONEHARNESS_BIN` names, else the one on its `PATH` or beside llmlint-test.

It links neither onevcs nor llmlint-test, so it brings no libgit2 into your build.

## Use the components

[`@llmlint/ui`](https://www.npmjs.com/package/@llmlint/ui) holds the page and each part of
it as React components, over this API or over documents you give them:

```tsx
import "@llmlint/ui/styles.css";
import { createHttpSource } from "@llmlint/ui/data";
import { LlmlintExplorer } from "@llmlint/ui/explorer";

<LlmlintExplorer source={createHttpSource({ baseUrl: "/quality/llmlint" })} />;
```

## Show chosen rules with examples in another product

A guide that explains some of your rules needs no server: two documents hold the rules and
their examples, and are written when you build it.

```sh
llmlint rules --all --format json > rules.json
llmlint-test examples --format json > examples.json
```

```tsx
import { createStaticSource, LlmlintDataProvider } from "@llmlint/ui/data";
import { RuleSetView } from "@llmlint/ui/rules";
import { createStaticTestSource, LlmlintTestDataProvider, RuleExamples } from "@llmlint/ui/tests";

<LlmlintDataProvider source={createStaticSource({ ruleSet })}>
  <LlmlintTestDataProvider source={createStaticTestSource({ examples })}>
    <RuleSetView
      rules={["errors_name_next_action", "buttons_have_labels"]}
      renderRule={(rule) => (
        <section>
          <h2>{rule.name}</h2>
          <p>{rule.description}</p>
          <RuleExamples rule={rule.id} />
        </section>
      )}
    />
  </LlmlintTestDataProvider>
</LlmlintDataProvider>;
```

Each example comes from a real commit that a test case holds the rule to, with the lines it
is about and why. The [package's README](https://github.com/nickderobertis/llmlint/blob/main/llmlint-ui/packages/ui/README.md) covers its look and the
props that draw each part your own way.
