# llmlint-test

Tests for [llmlint](../README.md) rules, checked against commits you register.

A rule is only as good as its verdicts. llmlint-test lets you pin a rule's
behaviour to real history. You register a commit that should fail a rule (or
pass it, or not concern it at all) and say so in a case file. From then on,
`llmlint-test run` asks today's rules about exactly that commit's change, so a
rewording that stops catching the violation shows up as a failing test.

Each case runs in a temporary snapshot of the commit's parent, never in your
checkout. Today's instruction files (`AGENTS.md`, `CLAUDE.md`) and llmlint
configs are laid over the snapshot where they belonged back then, then the
commit's own change is applied and llmlint judges that diff.

## Install

llmlint-test is released on its own, versioned and tagged `llmlint-test-v*`
apart from llmlint. It runs two programs: **llmlint** (`llmlint-test` needs
llmlint 0.4.27 or newer), and **oneharness**, which llmlint judges through and
llmlint-test's own judge uses for `rationale` and `at` expectations. Pick one route:

- **pip** (a complete install): `pip install llmlint-test-cli` installs
  `llmlint-test` with `llmlint-cli`, which brings `oneharness-cli`, so it can
  run a suite as is. `pipx install llmlint-test-cli` or `uv tool install
  llmlint-test-cli` do the same in a tool environment of their own.
- **npm** (a complete install, Node 18+): `npm install -g @llmlint/test`
  installs `llmlint-test` with `@llmlint/cli`, which brings `oneharness-cli`;
  its launcher points llmlint-test at those two unless you set
  `LLMLINT_TEST_LLMLINT__BIN` or `LLMLINT_TEST_JUDGE__ONEHARNESS_BIN`
  yourself. `npm install --save-dev @llmlint/test` then `npx llmlint-test`
  works per project. npm carries the releases after 0.1.2; to pin 0.1.2 or
  earlier, use pip, cargo or a release archive. The binary arrives as an
  optional dependency, so an install with `--omit=optional` has nothing to
  run: the launcher says so, and reinstalling without that flag fixes it.
- **cargo**: `cargo install llmlint-test --locked`. This installs
  `llmlint-test` only: also install llmlint and oneharness, for instance with
  `pip install llmlint-cli` or `npm install -g @llmlint/cli` (each brings
  oneharness), or `cargo install
  llmlint --locked` plus `pip install oneharness-cli`.
- **release archive**: download `llmlint-test-v<version>-<target>.tar.gz`
  (`.zip` on Windows) from a
  [`llmlint-test-v*` release](https://github.com/nickderobertis/llmlint/releases),
  or let llmlint's install script pick the newest one (it lists the
  `llmlint-test-v*` tags with git), check it and put it on your PATH:

  ```sh
  curl -fsSL https://raw.githubusercontent.com/nickderobertis/llmlint/main/scripts/install.sh | sh -s -- --package llmlint-test
  ```

  It verifies the archive against its Sigstore bundle (with `cosign`,
  `sigstore` or `gh`, when installed) or its published SHA-256, and takes
  `--version llmlint-test-v<version>` (which needs no git) and `--to <dir>`. The archive holds
  `llmlint-test` only: install llmlint and oneharness beside it with `pip
  install llmlint-cli`.

With no binary configured (`llmlint.bin`, `judge.oneharness_bin`),
llmlint-test looks for `llmlint` and `oneharness` on PATH first, so the
llmlint you have chosen is the one tested, then beside its own binary, where
a tool environment puts them. A run that finds neither says which is missing
and how to install it. An llmlint older than 0.4.27 is
refused, naming its version and what it lacks, where a suite cannot run without that.
One that lacks only what keeping the [suite run](#history) needs still runs it, with a
warning that it is not kept.

From a clone, `cargo install --locked --path llmlint-test` builds this tree.

## Usage

```sh
# 1. Register a commit (any revision in HEAD's history). It is checked as a
#    case would be, then added to llmlint-tests/cases.yaml.
llmlint-test register HEAD~3
#    Or one only a pull request holds, by the pull request's number:
llmlint-test register 3f0c2a9d2e1b --pull-request 12

# 2. Write what each rule should say about it, under `expect:`.

# 3. Validate and prepare every case, with no model turn: refusals, warnings
#    and per-phase timings.
llmlint-test check

# 4. Run every case (llmlint, and the judge for what only a rationale can decide).
llmlint-test run
llmlint-test run 'auth-*' --deny-warnings --format json
llmlint-test run --all-rules   # judge every rule, not only the expected ones

# 5. Show a rule by its cases: passing and failing examples, with no model turn.
llmlint-test examples --rule errors_have_context

# 6. Look back: which cases go wrong, and how a rule has fared since it was reworded.
llmlint-test history cases
llmlint-test history evaluations --rule errors_have_context
```

Commands:

| Command             | What it does                                              |
| ------------------- | --------------------------------------------------------- |
| `register <commit>` | Add a case for a commit (`--pull-request`, `--name`, `--file`). |
| `check [CASES]...`  | Validate and prepare cases; no model turn.                |
| `run [CASES]...`    | Run cases; exits 1 on a failed expectation or refused case (`--all-rules`). |
| `examples [CASES]...` | Give each verdict the cases expect as an [example](#examples) of its rule (`--rule`, repeatable); no model turn. |
| `history <question>` | Ask about [past suite runs](#history); no model turn. |
| `schema [NAME]`     | Print the JSON Schema of the settings (`config`), a case file (`case`), or a [document](#documents); with no name, of every document in one. |

Every command but `history` also takes these options (`history` takes `--set` and
`--format`):

- `--cwd DIR`: where to run.
- `--config FILE`: the settings file. The default is `llmlint-test.yaml` in the working directory.
- `--set path=value`: set one setting; repeatable.
- `--format human|json`: how the result is printed.

A `CASES` filter is a case name or a glob over names. A filter that selects
nothing is an error.

Exit codes:

- **0**: every case passed (or was ready, for `check`).
- **1**: a case failed, was refused or errored, or `examples` left one out. With
  `--deny-warnings`, an unacknowledged warning also gives 1, and so does a
  commit `register` refused.
- **2**: a usage, settings or case-file error, or an llmlint too old.

## Case files

```yaml
schema_version: 1
cases:
  - name: logs-without-context
    commit: 3f0c2a9d2e1b7c4a5d6e7f8091a2b3c4d5e6f708 # full id
    base: 1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d   # its only parent; null for a root commit
    subject: "feat(api): log failures"               # optional; names a counterpart after a rebase
    pull_request: 12                                 # optional; the pull request whose history holds the commit
    instructions:                                    # optional, this case only
      map: { docs/AGENTS.md: documentation }
      ignore: ["scratch/**"]
    acknowledge: ["config-changed:llmlint.yml"]      # optional, this case only
    expect:
      - { rule: errors_have_context, result: fail }  # judged, and failed
      - { rule: docs_are_short, relevant: false }    # not judged at all
      - { rule: errors_have_context, rationale: "names the bare log call in handler.rs" }
      - { rule: errors_have_context, at: { file: src/handler.rs, range: "48:14-27" } }
```

An expectation gives exactly one of these keys:

- **`result: pass|fail`**: the rule was judged with that verdict. If the rule
  was not judged at all, the expectation fails and says so.
- **`relevant: true|false`**: whether the rule was judged (passed or failed).
- **`rationale: <text>`**: a judge decides whether llmlint's rationale for the
  rule says this.
  - All of a case's rationale expectations are decided in one judge call,
    through oneharness.
  - The rule needs rationales on. If they are off, the case is refused before
    any model turn, naming the setting: `llmlint.args: [--rationales]`, or the
    rule's own `rationale:`, which wins.

- **`at: { file, range }`**: the place in the commit's change the verdict must
  be about. See [Places](#places).

`llmlint-test schema case` prints the full schema.

### Places

A verdict can be right by accident: the rule fails, but over another line. `at`
holds it to a place. `range` is one of:

- a line, `48`;
- lines, `45-48`;
- characters, `"48:14-27"` within one line or `"48:14-49:6"` across lines.

Lines and characters count from 1, and both ends are included. An accented
letter written as one code point counts as one character; an emoji made of
several counts as several. Add `side: before` to name removed lines, by their
numbers (and the file's name) before the change.

What meets it depends on what llmlint said of the rule:

- **It failed**: llmlint names a line inside the place. Naming other places too
  is allowed. When it names only others, the expectation fails and says where
  llmlint pointed. llmlint names lines and not characters, so characters say
  which words are meant and match by their lines.
- **It passed**: llmlint names no line, so the judge that decides `rationale`
  decides, in the same one call, whether llmlint's rationale is about what
  stands there. A case that expects the rule to pass therefore needs rationales
  on, as `rationale` does.
- **It was not judged**: the expectation fails.

The commit is fixed, so a range never moves. `check` and `run` print the text at
each one, so you can see what it covers. Every line of a range must be one the
commit's diff shows, and at least one must be changed; anything else is refused
before any model turn.

### Commits only a pull request holds

A repository that squash-merges keeps none of a pull request's own commits on
its main line: not the state a reviewer objected to, nor the commit that fixed
it. Register such a commit by the pull request's number on the host of the
repository's `origin` (GitHub today):

```sh
# Pull request 12 was squash-merged. 3f0c2a9d2e1b is the commit a reviewer objected to.
llmlint-test register 3f0c2a9d2e1b --pull-request 12 --name logs-without-context
```

The case gets `pull_request: 12`. Its commit must then be that pull request's
head or one of its ancestors, rather than in HEAD's history. Without
`pull_request`, a case's commit must be in HEAD's history.

`check`, `run` and `register` fetch what they need from `origin`, with the
credentials git already uses for it, in one fetch before validating:

- Any clone can run the case, with nothing fetched by hand. A clone that
  already holds the case's history makes no network access for it.
- Your branches, HEAD, index and working tree do not move.

Everything else about the case is the same. Files placed by directory follow
renames through the history the commit shares with HEAD.

## Before any model turn: is the commit still the one registered?

Every case is validated before any is run. A refusal names the case, what moved
and what to do:

| Refusal | When |
| --- | --- |
| `history-missing` | A shallow clone lacks the commit, its base, or the history between HEAD and a pull request's commit that says where a carried file belongs. Fetch more history. This is never called a rewrite. |
| `pull-request-unavailable` | The history of the case's `pull_request` could not be had. Names the pull request and [why](#why-a-pull-request-is-unavailable). |
| `commit-missing` | The commit is gone: history was rewritten. Names the likely counterpart (same subject in today's history) and its parent. |
| `not-in-history` | The commit is no longer in HEAD's history (rebased, reordered). Names the counterpart. For a case with `pull_request`: the commit is no longer in that pull request's history, because it was force-pushed or rewritten. Names the pull request and its head; re-register the case at a commit it holds now. |
| `merge-commit` | A merge. Register the commit that brought the change in instead. |
| `base-mismatch` | The commit's parents are not the stored `base`. Names both. |
| `unknown-rule` | An expectation names a rule today's configs do not declare. |
| `rationales-off` | A `rationale` expectation, or an `at` on a rule the case expects to pass, on a rule with rationales off. |
| `place-not-in-change` | An `at` names a file or lines outside the commit's own change, or runs past the end of a line or of the file. Says which. |

`register` refuses the same commits.

### Why a pull request is unavailable

`pull-request-unavailable` gives one of these reasons:

- **The clone has no `origin`.** Add the repository the pull request was opened
  on as `origin`.
- **`origin` is on a host llmlint-test cannot fetch pull requests from.** The
  message names it.
- **The host has no pull request of that number.** Correct the number.
- **The host refused access.** Check the credentials git uses for `origin`. A
  host that hides private repositories answers this way for one you cannot read.
- **The host could not be reached.** The message carries git's own words. Run
  again once it can be.

## What carries over from today

Carried files are:

- every instruction file (`instructions.names`) in the working tree that git
  does not ignore, uncommitted and untracked ones included (one git ignores,
  such as a local note or one under `target/` or an installed dependency, is
  not discovered, nor is one in a submodule or another repository nested in
  this one);
- every llmlint config llmlint discovers, and the local rules files those
  configs load;
- the oneharness configs the configs name, and the discovered `oneharness.toml`.

They are read from your working tree and placed like this:

- **By directory** (instruction files, configs): at the historical location of
  its directory, found by following renames from HEAD back to the commit.
  Root files stay at the root.
- **By reference** (a rules file a config names by a relative path): at that
  path from wherever the config was placed.
- **oneharness configs**: at their own path. A file outside the repository is
  used in place.

The snapshot's historical files of these kinds are removed first, except
paths the commit itself changes:

- An instruction file the commit changes keeps the commit's version. This
  gives an `instruction-changed:<path>` notice.
- Any other carried file the commit changes stays at today's version and is
  left out of the judged diff. This gives a `config-changed:<path>` warning.

A file with no single place is not carried, with a warning:

- its directory has no counterpart at the commit, or
- the directory was gathered from several.

When a config needs that file, the warning says the config will not load as
today. Use `instructions.map` (file → historical directory) or
`instructions.ignore` (globs) in the settings or a case to reach zero warnings.

Warning keys, for `acknowledge`:

- `instruction-not-placed:<path>`
- `carried-not-placed:<path>`
- `config-changed:<path>`
- `unknown-rule-ignore:<path>:<rule>`: llmlint found an inline ignore naming a
  rule today's configs no longer declare.

An acknowledged warning is reported and never fails a run.

llmlint runs as `llmlint lint --diff --diff-base HEAD --format json
--unknown-rule-ignores warn`, plus `llmlint.args` and where [its run is
kept](#history). Arguments that would change the diff, its base, config discovery or
the report format are refused by name, and so are `--history`, `--history-dir`,
`--history-max-runs`, `--history-diffs` and `--no-history-diffs`, naming the setting
that holds each. Releases before llmlint-test kept a history accepted those five, so a
settings file that passes one must now drop it. `--no-history` is still accepted, and
does nothing.

## Which rules are judged

By default each case judges only the rules its `expect:` entries name, every
kind counted (`result`, `relevant`, `rationale`, `at`), so no model call goes to a
rule nobody reads. A rule expected `relevant: false` is still selected, so the
case sees whether llmlint judged it. For the case above, llmlint runs as:

```sh
llmlint lint --diff --diff-base HEAD --format json --unknown-rule-ignores warn \
  <llmlint.args> --rule docs_are_short --rule errors_have_context
```

To judge every rule llmlint selects on its own, as a plain `llmlint lint`
does, with no `--rule` added:

- for one run, `llmlint-test run --all-rules` (the SDK's `all_rules: true`);
- for every run, `llmlint: { rules: all }` in `llmlint-test.yaml` (or
  `--set llmlint.rules=all`, `LLMLINT_TEST_LLMLINT__RULES=all`).

`--all-rules` wins over the setting: it judges every rule even under
`rules: expected`.

When `llmlint.args` names rules itself (`--rule NAME` or `--rule=NAME`), that
is the selection: llmlint-test adds no `--rule`, under either setting, so an
expected rule `args` leaves out is not judged and its `result` expectation
fails. A case with no expectations adds no `--rule` either. `--agent` in
`llmlint.args` still narrows the expected rules to that agent's, as in
llmlint.

## Settings (`llmlint-test.yaml`)

```yaml
cases: ["llmlint-tests/**/*.yaml"]   # case-file globs, relative to this file
llmlint: { bin: null, args: [], rules: expected }   # bin null: llmlint on PATH, else beside llmlint-test; rules: expected|all
judge: { oneharness_bin: null, harness: claude-code, model: null, timeout_secs: 300 }
max_parallel: 4
instructions: { names: [AGENTS.md, CLAUDE.md], map: {}, ignore: [] }
acknowledge: []
history: { enabled: true, dir: null, max_suites: null, diffs: true, discovery: [] }   # see "History"
```

Each setting resolves in this order, first match wins:

1. `--set path=value` (CLI) or the SDK's `set`.
2. The environment, `LLMLINT_TEST_<PATH>`, with each `.` written `__`, for
   example `LLMLINT_TEST_JUDGE__MODEL=opus`.
3. The project's settings file.
4. The user-level settings file, `~/.llmlint-test.yaml`, which takes any setting.
5. The default.

A value is JSON, except that a string setting takes bare text.

The `cases` globs see the tree as git does: every file git does not ignore,
tracked or not, and nothing in a submodule or another repository nested in this
one. Symlinks are followed: a symlinked case file is read through its link, and
the case files beneath a symlinked directory are found under the link's path. A
link leading back to a directory it is under is an error.

A directory that cannot be read is an error too, for case files and instruction
files alike, since what it holds is unknown. This includes a directory git
ignores, such as a data volume another user owns: make it readable, or move it
out of the repository. What is inside an ignored directory is never searched.

`llmlint-test schema config` prints the schema.

## Examples

The cases that test a rule are also the best explanation of it. `llmlint-test
examples` gives one example for each `result: pass` or `result: fail` the
selected cases expect:

- the commit's own change as a diff, with a link to the commit where its host
  has a page for it;
- the rule's id, as `llmlint rules --all` gives it in your checkout;
- every place (`at`) and `rationale` the same case expects of that rule.

`--format json` prints them as the `rule-examples` [document](#documents), for
any product to show. No model is asked. A pull request's history is fetched as
for `check`. A case whose commit cannot be had, or whose place is not in its
change, is left out and named on standard error, and the exit code is 1.

It needs an llmlint with `rules --all`.

## History

`run` keeps every suite run, so you can see whether a reworded rule got better and
which case keeps going wrong. The report gives the run's id as `history_id`.

**What is kept.** For each suite run: the repository, the directory and the harness's
labels (`ONEHARNESS_HISTORY_LABELS`); each case with its commit, status and every
expectation beside what llmlint said; and how every rule llmlint judged came out,
expected or not. Behind each case, llmlint keeps its own lint run: the rules, the diff
and the way to the judge's conversation, whose transcript stays in oneharness's
history. `check` keeps nothing.

**Where.** In `llmlint-test/history` in your data directory (`~/.local/share`, or
`$XDG_DATA_HOME`; `%LOCALAPPDATA%\llmlint-test\data\history` on Windows), readable by
your account only. It is beside llmlint's own history and never inside it, so a test
never counts as a rule catching something in real work. Nothing is sent anywhere, but
**the text of the changes you test is in it**: set `history.diffs: false` to keep none
of that text, or `history.enabled: false` to keep nothing.

```sh
llmlint-test history suites                    # the suite runs, newest first
llmlint-test history suite <ID>                # one, with every case it ran
llmlint-test history cases                     # every case; those last not as expected first
llmlint-test history case <NAME>               # one case's runs (--repository where two have the name)
llmlint-test history evaluations --rule <RULE> # every time a test judged a rule, by name or id
llmlint-test history run <SUITE> <CASE>        # the lint run behind a case
llmlint-test history run --session <ID>        #   or the one a oneharness session judged
llmlint-test history diff <SUITE> <CASE>       # the change it judged
llmlint-test history conversation <SUITE> <CASE> <INDEX>   # a judge's whole transcript
llmlint-test history usage                     # the disk it takes, by repository
llmlint-test history prune --keep 20           # what removing all but the newest 20 would free
llmlint-test history prune --keep 20 --yes     # and removing them
llmlint-test history refresh                   # ask other machines' suite runs for what is new
```

- **Filters.** The lists take `--repository`, `--rule`, `--status`, `--as-expected
  yes|no`, `--search`, `--since`, `--until`, `--sort`, `--limit` and `--cursor` where
  they apply (`--help` says). Without dates they cover the last 90 days; `cases` lists
  every case ever run.
- **Without an llmlint.** `run`, `diff` and `conversation` ask llmlint about its own
  records, and need one at least as new as the one that wrote them: an older one is not
  asked, and the answer names the version needed. The rest reads llmlint-test's own
  record.
- **Space.** `history usage` says what is taken. `history prune` removes suite runs with
  their lint runs, by `--before DATE`, `--keep N` for each repository, or `--suite ID...`,
  and only with `--yes`. `history.max_suites` does it as you go. A suite killed while it
  ran is in no list, and the next prune covering its start removes what it left.
- A suite run that cannot be kept, on a full disk for instance, is a warning: the
  result and the exit code are the suite's.

| Setting | What it holds |
| --- | --- |
| `history.enabled` | Whether suite runs are kept: `true`. |
| `history.dir` | Where. A relative directory is under the settings file that names it, or the working directory; `~/` is your home. |
| `history.max_suites` | How many of its newest suite runs each repository keeps: `null`, no limit. |
| `history.diffs` | Whether the text of the tested changes is kept: `true`. |
| `history.discovery` | Programs that supply [suite runs from somewhere else](#suite-runs-from-somewhere-else): `[]`. |

A history question covers every repository, so it reads these from `--set`, the
environment and `~/.llmlint-test.yaml`, never from a project's file. Set `history.dir`
in the user-level file, or `run` keeps suite runs where no question looks. llmlint's own
`history` `history` settings change nothing here, nor these llmlint's.

### Suite runs from somewhere else

A **discovery plugin** is a program, in any language, that supplies suite runs kept
somewhere other than this machine: on a build server or a colleague's laptop. With one
registered, every question above covers this machine's suite runs and the plugin's
together, each naming its source. With none, nothing changes.

Register it in the user-level settings file, `~/.llmlint-test.yaml`. This one is
[tests/discovery-plugin](tests/discovery-plugin/plugin.mjs) in this directory, which
gives the made-up suite runs of a folder:

```yaml
history:
  discovery:
    - name: other-machine
      command: ["bun", "/path/to/llmlint/llmlint-test/tests/discovery-plugin/plugin.mjs", "/path/to/llmlint/llmlint-test/tests/discovery-plugin/documents"]
```

```console
llmlint-test history refresh
llmlint-test history suites --discovered-by other-machine --since 2026-06-01
llmlint-test history evaluations --rule docs_hold --since 2026-06-01
llmlint-test history conversation 20260605T140000Z-0b1c2d3e-ffeeddccbbaa998877665544 split 0
```

- **The program form is llmlint's own**: how a program is started, what an entry's
  `name`, `command` and `env` hold, the variables it sees, the limits, `cursor` and
  `more`. llmlint's README [describes it](../README.md#history-from-somewhere-else).
  Only the documents differ (below).
- **A question never waits for a plugin.** It answers from what was indexed when the
  plugin was last asked, and its text says when that was. `history refresh` asks for
  what is new, and `--refresh` on any question does so first. `run`, `diff` and
  `conversation` of a plugin's suite run are the exception: the plugin is asked each
  time, and one that does not answer is `unreachable`.
- **`--discovered-by NAME`** keeps a list and its counts to one source; `local` is this
  machine. A row of `suites` names its source, and a case or an evaluation its suite run.
- **A plugin that fails** hides nothing. What it gave before still shows, and
  `discovery` in each list (a line below the text) says what kind of failure it was.
- **A suite run given twice is one**: this machine's, else the first plugin's
  registered. Rules keep the ids a plugin gives, so one rule's tests are together
  wherever they ran; a file of the plugin's own machine is `<plugin name>:<path>` where
  this machine's is `local:<path>`.
- **Plugins are only read.** `usage` counts what they gave apart, and `prune` refuses
  their suite runs. Take an entry out of the file and what was indexed from it is
  deleted; leaving it out of one call deletes nothing.

`--set history.discovery=JSON` and `LLMLINT_TEST_HISTORY__DISCOVERY` take the same list as
JSON and replace the one below them; `[]` is this machine alone. In a project's
`llmlint-test.yaml` it is refused: a repository you clone must not name a program to run.
llmlint's registrations are not read here, nor these by llmlint. One program can serve
both: register it in each, with an argument that says which is asking.

**Writing one.** `llmlint-test schema test-discovery-request` and `llmlint-test schema
test-discovery-answer` print what the two documents hold.

| Request | Answer |
| --- | --- |
| `{"schema_version": 1, "request": "discover", "cursor": null}` | `{"schema_version": 1, "suites": […], "evaluations": […], "wordings": […], "cursor": "…", "more": false}`: the suite runs since `cursor`, every rule judged in them, expected or not, and the wording behind each `definition_digest` |
| `{"schema_version": 1, "request": "read", "suite": "<id>", "case": "<name>", "what": "run", "index": null}`; `what` is `run`, `diff` or `conversation`, the last with an `index` | `{"schema_version": 1, "lint": {…}}`, a `test-lint` |
| any | `{"schema_version": 1, "error": {"kind": "auth", "retry_after_seconds": null}}` |

An answer is taken whole or refused as `invalid-answer`. Beside its schema, each suite
run is given once and counts its own cases, each evaluation is of a case it ran and of a
rule judged there once, and a rule's id is its source's id, `#` and its name. An address
that is not `http` or `https` is dropped.

## Documents

Suite runs, cases, what they say of each rule, and the examples they make have
one declared JSON shape each. `llmlint-test schema NAME` prints a document's JSON
Schema (2020-12), `rule-examples`, `test-suite` and `test-case` among them;
`llmlint-test schema --help` lists them all. With no name it prints one schema
whose `properties` map every document's name to its type. `llmlint-test examples
--format json` writes `rule-examples`, and `history <question> --format json` the
others: `test-suites`, `test-suite`, `test-cases`, `test-case`, `test-evaluations`,
`test-lint`, `test-usage`, `test-prune` and `test-refresh`. The two `test-discovery`
documents are what llmlint-test and a [discovery
plugin](#suite-runs-from-somewhere-else) write to each other.

Each is one JSON object with `schema_version: 1`, where a fact that was never
recorded is `null`. A reader should ignore members it does not know: a new
optional member keeps the version, and any other change raises it. Where a
document holds one of llmlint's own, its schema carries `x-llmlint-schema`, the
name `llmlint schema` describes it by.

## From TypeScript and Python

`examples` and every `history` question is a typed function too, in packages that nothing
else here brings in:

| Question | [`@llmlint/test-sdk`](sdks/typescript/README.md) | [`llmlint-test-sdk`](sdks/python/README.md) |
| --- | --- | --- |
| examples from test cases | `ruleExamples` | `rule_examples` |
| suite runs, one with its cases | `testSuites`, `testSuite` | `test_suites`, `test_suite` |
| test cases, one case | `testCases`, `testCase` | `test_cases`, `test_case` |
| every time a test judged a rule | `testEvaluations` | `test_evaluations` |
| a case's lint run, its diff, a verdict's transcript | `testRun`, `testDiff`, `testConversation` | `test_run`, `test_diff`, `test_conversation` |
| asking discovery plugins for what is new | `testRefresh` | `test_refresh` |
| space used, removing suite runs | `testUsage`, `testPrune` | `test_usage`, `test_prune` |

`npm install @llmlint/test-sdk` or `pip install llmlint-test-sdk`. Each function runs the
installed `llmlint-test` (an explicit `program`, else `LLMLINT_TEST_BIN`, else the one
installed beside it, else `PATH`), takes the command's flags by name, and gives the
document `--format json` prints. A rule's id is the same in
[llmlint's SDKs](../sdks/typescript/README.md), so a rule's tests stand beside its
history when both are asked with it.

## Rust SDK

The CLI parses into the SDK's `Request`, so each option means the same in both:

```rust
use llmlint_test::{Options, SuiteRequest};

fn main() -> Result<(), llmlint_test::Error> {
    let report = llmlint_test::run(&SuiteRequest {
        options: Options { set: vec!["max_parallel=2".into()], ..Options::default() },
        cases: vec!["auth-*".into()],
        deny_warnings: true,
        ..SuiteRequest::default()
    })?;
    assert!(report.ok);
    Ok(())
}
```

`llmlint_test::register`, `check`, `examples` and `schema` mirror the other
commands. `History` answers the history questions, one method each:

```rust
use llmlint_test::history::query::CasesQuery;
use llmlint_test::History;

fn main() -> Result<(), llmlint_test::Error> {
    // The settings of the command line, `set` included.
    let history = History::open(&[])?;
    for case in history.cases(&CasesQuery::default())?.rows {
        println!("{}: {}", &*case.name, case.status.as_str());
    }
    Ok(())
}
```

`history.refresh` asks discovery plugins for what is new, and
`history.refreshed(…)?.cases(…)` does so before a question. `Request::execute` runs any
command.
