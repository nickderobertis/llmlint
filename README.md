# llmlint

![llmlint's live progress view: rules resolving one by one as their judges return, then clearing to reveal the report](docs/screenshots/demo.gif)

**The next generation of linting: an LLM as a judge.** `llmlint` enforces the
code-quality checks a human reviewer normally makes — adherence to architectural
patterns, coding-style intent, alignment to organization objectives — that
deterministic linters can't express. It is **additive** to your existing linters,
not a replacement: keep using deterministic tools for everything they can already
check, and reach for llmlint only for the judgment calls.

Each check is a **rule**: a statement about your code that is judged `true`
(holds) or `false` (a violation). A single fast Rust binary, llmlint **batches**
your rules into as few harness calls as it can, then drives a real coding harness
(Claude Code, Codex, Cursor, …) through
[`oneharness`](https://github.com/nickderobertis/oneharness) to read the relevant
files and decide, and reports the violations — with file and line numbers where
they can be pinned down. Because the gate is "just a config file," llmlint drops
into CI next to your other linters.

By default llmlint reports the failing rules (with the locations it could pin
down) and a one-line summary — passing, skipped, and not-relevant rules are just
counted:

![llmlint's default report: a red FAIL with its pinned violation and a colorized summary line counting passed, failed, skipped, and not-relevant rules](docs/screenshots/lint-default.svg)

Add `-v` to itemize *every* rule (passed, skipped, and not relevant too) and to
print the oneharness debug view — the exact `oneharness run …` command and the
raw result for each judge — to **stderr**, so the report on stdout stays clean:

![llmlint's verbose report: green PASS, red FAIL, yellow SKIP, and dim N/A not-relevant lines above the summary](docs/screenshots/lint-verbose.svg)

<details>
<summary>The <code>-v</code> debug view (oneharness command + raw result per judge, on stderr)</summary>

![llmlint's -v oneharness debug view: the exact oneharness run command and the raw JSON result for each judge](docs/screenshots/lint-debug.svg)

</details>

> These are real captures of the CLI, rendered from the actual colorized output
> by [`just screenshots`](screenshots/AGENTS.md) and gated by
> [screencomp](https://github.com/nickderobertis/screencomp).

The exit code is unaffected by verbosity (`0` all-pass, `1` a violation, `2`
the run couldn't complete); operational errors are always shown. Use
`--format json` for the full machine-readable report.

The human report is **colorized** — green `PASS`, red `FAIL`/`ERROR` — when
stdout is a terminal. Coloring follows the [`NO_COLOR`](https://no-color.org)
convention and a `--color <auto|always|never>` flag: `auto` (the default) colors
only an interactive terminal, `always` forces it (e.g. through a pager or to
capture a screenshot), `never` disables it. `--format json` is never colorized.

While the judges run, llmlint draws a **live progress view** on stderr — rules
resolving one by one as their judges return (the GIF above) — then clears it and
prints the report. Like the color, it is audience-aware: `--progress
<auto|always|never>` (default `auto`) shows it only for an interactive human — a
terminal, not CI, and **not an AI coding agent** (Claude Code, Codex, Cursor,
detected via their environment variables). Piped, redirected, in CI, or captured
by an agent, the view is fully suppressed so it never spams a log or an agent's
context — the report on stdout, and `--format json`, are byte-for-byte the same
either way.

## How it works

1. You declare **rules** (and optionally **agents** that group them) in a YAML
   config — like any other linter.
2. For each agent, llmlint renders a system prompt from a template (the rules +
   the target file paths) and calls `oneharness run` with a generated **JSON
   Schema** for structured output. oneharness constrains and validates the
   harness's answer, so llmlint gets a checked verdict per rule, not prose.
3. The harness reads the target files on demand with its own tools to gather
   evidence, then returns `{ "rule_name": { "holds": bool, "violations": [...] } }`.
4. llmlint aggregates (majority vote across judges when configured), reports, and
   exits non-zero if any rule was violated.

llmlint **shells out to oneharness** — it is a runtime prerequisite (see Install).

## Install

`llmlint` needs the `oneharness` binary on your `PATH`.

```console
# One step via pip: prebuilt binaries for llmlint AND oneharness (a dependency)
pip install llmlint-cli

# Or one step via npm: the same prebuilt binaries (Node 18+)
npm install -g @llmlint/cli

# Or piece by piece:
# 1) oneharness (the harness driver)
curl -fsSL https://raw.githubusercontent.com/nickderobertis/oneharness/main/scripts/install.sh | sh
#    (or: cargo install --git https://github.com/nickderobertis/oneharness --locked)

# 2) llmlint
curl -fsSL https://raw.githubusercontent.com/nickderobertis/llmlint/main/scripts/install.sh | sh
#    (or: cargo install llmlint --locked)
#    (or, without a crates.io release: cargo install --git https://github.com/nickderobertis/llmlint --locked)

llmlint doctor      # confirms oneharness is reachable
```

The installer honors `LLMLINT_VERSION` / `LLMLINT_INSTALL_DIR` (or the `--version`
/ `--to` flags), works on Linux, macOS, and Windows under a POSIX shell
(Git Bash / MSYS / WSL), and refuses a binary it cannot verify. Each tagged
release publishes prebuilt binaries for those platforms, each with a SHA-256
checksum and a keyless [Sigstore](https://www.sigstore.dev/) build-provenance
attestation bundle (`.sigstore.json`); on native Windows PowerShell, use
`cargo install llmlint --locked`.

**Via npm.** `npm install -g @llmlint/cli` (or `npm install --save-dev
@llmlint/cli`, then `npx llmlint`) installs a small Node launcher plus the
prebuilt binary for your platform (Linux x64/arm64, macOS arm64, Windows x64),
and brings [`oneharness-cli`](https://www.npmjs.com/package/oneharness-cli)
along, which the launcher points llmlint at unless you set
`LLMLINT_ONEHARNESS_BIN` yourself. Packages are published with npm provenance
(`npm audit signatures` checks them). npm carries the releases after 0.4.19; to
pin 0.4.19 or earlier, use pip, cargo or a release archive. The binary arrives
as an optional dependency, so an install with `--omit=optional` has nothing to
run: the launcher says so, and reinstalling without that flag fixes it.

**Via pip.** Each release also ships per-platform wheels wrapping the same
prebuilt binary, so anywhere Python is present, `pip install llmlint-cli` (or
`uv tool install llmlint-cli` / `pipx install llmlint-cli`) is a seconds-fast
binary install with no Rust toolchain — handy in restricted-egress environments
where package registries are reachable but `github.com` is not. It depends on
[`oneharness-cli`](https://pypi.org/project/oneharness-cli/), so the `oneharness`
runtime prerequisite comes along automatically — one pip install is a complete,
working setup. That includes tool-isolating installers: `uv tool install` and
`pipx` link only llmlint itself onto your `PATH`, but llmlint also looks for
`oneharness` beside its own executable — where those tools place dependency
binaries — so no extra flags are needed. (The PyPI package is `llmlint-cli` — PyPI reserves names too
similar to existing projects — but the installed binary is `llmlint`.) Wheels are published
with PyPI [Trusted Publishing](https://docs.pypi.org/trusted-publishers/) and
carry [PEP 740](https://peps.python.org/pep-0740/) attestations — the same
Sigstore build provenance as the GitHub release assets.

**Tool execution must be inline.** llmlint's judge reads the files it reviews
through the harness's own tools (Read/Bash), so it needs a harness deployment
that **executes tools inline**. In a bridged/managed session — e.g. one where
Claude Code defers every builtin tool to an external controller (an empty
`tengu_non_deferrable_builtins`) — the harness only *proposes* the tool and
stops, so the judge never gets a verdict. llmlint detects this and says so,
naming the deferred tool and pointing you to a standalone shell or CI, instead
of the opaque "no JSON value could be extracted" you'd otherwise chase. Confirm
a deployment up front with `llmlint doctor --probe`: it makes one trivial
tool-using call and checks the harness actually ran it. (The deferral is
reported as a named `tool_deferred` failure, which oneharness has carried since
0.3.21; llmlint itself needs oneharness ≥ 0.14.0, the release that lets it ask
`run` for its JSON report with `--format json`.)

**Behind a mirror.** In a network that can reach a release-proxy mirror but not
`github.com`, point the archive download at it:

```console
LLMLINT_RELEASE_BASE_URL=https://mirror.example/llmlint \
  curl -fsSL https://raw.githubusercontent.com/nickderobertis/llmlint/main/scripts/install.sh | sh
```

The archive comes from the mirror, but its integrity is checked against a trust
root the mirror does not control. If a Sigstore verifier is installed —
[`cosign`](https://github.com/sigstore/cosign), the official
[`sigstore`](https://pypi.org/project/sigstore/) Python client, or
[`gh`](https://cli.github.com/) — the installer downloads the `.sigstore.json`
bundle from the mirror and verifies it **offline** — no GitHub API — against the
keyless signature bound to this repo's release workflow; the trusted digest comes
from the *signed* attestation, so a mirror cannot forge it. With no verifier
installed it falls back to a `.sha256` fetched from canonical GitHub
(`LLMLINT_CHECKSUM_BASE_URL` overrides that root) — but it **refuses** a checksum
that shares the mirror's origin, since a tampered mirror would just serve a
matching tampered checksum. If nothing independent of the mirror can vouch for
the archive, the install aborts.

A verifier is one install away even where `github.com` itself is unreachable,
because all three ship through package registries:

```console
pip install sigstore                                        # PyPI
npm install -g @sigstore/cli                                # npm
go install github.com/sigstore/cosign/v2/cmd/cosign@latest  # Go module proxy
```

(`go install` fetches through `proxy.golang.org` and integrity-checks against the
`sum.golang.org` transparency log — it never contacts github.com.) So the pattern
for a restricted-egress host or sandbox image is: provision one verifier from
whichever registry is reachable, then run the installer with
`LLMLINT_RELEASE_BASE_URL` pointing at your mirror — every byte comes from the
mirror or a registry, and the signature still chains to the Sigstore root.
Elsewhere, `brew install cosign`, a distro sigstore package, or the
[`sigstore/cosign-installer`](https://github.com/sigstore/cosign-installer)
GitHub Action in CI all work too.

You also need a coding harness installed and authenticated (e.g. Claude Code).
See `oneharness list` / `oneharness detect --all`.

## Quick start

```console
llmlint init                 # write a starter llmlint.yml (config-lint plugin on)
llmlint init --with-template # ...and embed the prompt template to customize
$EDITOR llmlint.yml          # write your rules
llmlint                      # lint the configured files
llmlint src/api/**/*.rs      # ...or lint specific files
llmlint --format json        # machine-readable output
```

## Configuration

`llmlint.yml` (discovered by walking up from the working directory; override with
`-c/--config`, repeatable). Discovery is **nested** in both directions. Walking
**up**, *every* config found (one per directory) is merged, nearest first, so a
config beside the files being linted, a project config above it, and a user-level
config higher still layer together — the most-local config wins each top-level
scalar, every config contributes its rules, and a more distant config fills only
the gaps (the same nearest-wins precedence as [plugins](#plugins-shared-rule-sets)).
Walking **down**, a config in a subdirectory governs *its own* part of the project:
its `files` globs are rooted at that directory (a `frontend/llmlint.yml` with
`*.txt` matches `frontend/`'s files, never a same-named file elsewhere), so you can
keep per-area rules next to the code they check. A subtree config scopes *rules*,
not session-wide settings (model, timeout, template, rationales come from the
working directory and up); `--config` replaces the whole walk with no cascade.
`llmlint init` writes it with a leading
`# yaml-language-server: $schema=…` modeline pointing at llmlint's
[published JSON Schema](assets/llmlint.schema.json), so editors with the YAML
language server (e.g. VS Code's [YAML extension](https://marketplace.visualstudio.com/items?itemName=redhat.vscode-yaml))
give completion and validation as you write. Add the same line to a hand-written
config to opt in.

```yaml
version: 1                     # this config's published version (used when it is consumed as a plugin)

# Files this config's rules are about. Omit the whole block (or leave `include`
# empty) to lint every file in the tree from the current directory; `exclude` and
# `.gitignore` still apply. `exclude` is a hard denylist that always wins: a path
# it matches is never linted, and a per-rule `files.include` (below) narrows
# *within* the allowed set — it can't bring back an excluded path. The
# `--exclude <glob>` CLI flag (repeatable) adds to this denylist for one run.
# Files passed on the CLI are **intersected** with these globs (and each rule's
# own `files`): a file is judged by a rule only when both say so.
files:
  include: ["src/**/*.rs"]
  exclude: ["**/generated/**"]

# Require a short `rationale` for every verdict (default true). See Rationales below.
rationales: true

# A rationale matching this regular expression is placeholder text, not a
# judgment: the judge is re-asked, and one that never gives a real rationale is
# a judge error. Unset = the built-in default (only whitespace, or only
# `placeholder`, `duplicate placeholder`, `todo`, `tbd`, `n/a` or `...`, any
# case); a value replaces it; `""` turns the check off. See Placeholder
# rationales below.
rationale_placeholder_pattern: '^\s*([Tt][Oo][Dd][Oo]|[Ww][Ii][Pp]|see above)?\s*$'

# Default base for `--diff` (when `--diff-base` isn't passed). Any git revision —
# a branch, tag, commit, or `A..B`/`A...B` range. Set it to your default branch so
# a CI quality gate reviews whatever the current branch changed; unset = `HEAD`.
# A plain ref uses three-dot / merge-base semantics (like a PR's "Files changed"),
# so a branch that's behind its base doesn't see base-branch drift as its own
# changes; an explicit `A..B` range gets git's raw two-dot behavior.
diff_base: main

# The most characters one judge prompt may hold — template, rules, files and their
# diffs (default 1,000,000, under codex's 1,048,576-character turn limit). See
# Batching below; `--max-prompt-chars` overrides it for one run.
max_prompt_chars: 1000000

# Pull in shared rule sets / plugins with one line each. An entry is a local
# path or a URL (`http(s)://`, `file://`); pin a URL to a version with `@`.
plugins:
  - "https://raw.githubusercontent.com/nickderobertis/llmlint/main/assets/config_lint.yml@1"  # bundled: lints this config's own rules
  - "https://example.com/org-rules.yml@1.2.3"   # pinned; fetched + cached once
  - "./team-rules.yml"

# Agents group rules and add reviewer context + harness/model/batch config.
# YAML anchors let you share prompt text with zero framework support.
agents:
  architecture:
    harness: claude-code       # any id from `oneharness list`; omit to use oneharness's own default
    model: opus
    batch_size: 15             # rules per judge run (default 20)
    prompt_template: |         # appended to the master template before render
      You are a senior software architect reviewing service boundaries.

rules:
  - name: handlers_delegate_to_services   # unique, terse, descriptive
    description: |
      true when every HTTP handler delegates business logic to a service layer.
      false when a handler performs business logic (DB queries, domain rules)
      inline.
    agent: architecture        # optional; omit to use the default agent
    # override: true           # optional; extend a same-named plugin rule, inheriting unset fields
    judges: 3                  # optional; independent judges, majority wins (default 1)
    rationale: true            # optional; override the session-wide `rationales` for this rule
    relevance: true            # optional; when to evaluate — see Relevance below (default true)
    files:                     # optional; narrow the target files for this rule
      include: ["src/api/**"]  #   selects *within* the allowed set; the top-level
                               #   `files.exclude` still wins (can't re-include it)
      exclude: ["**/*_gen.rs"] #   `include` and `exclude` are inherited separately:
                               #   set only `exclude` and the rule keeps its config's
                               #   `include` (an `override`, its base rule's)
    metadata:                  # optional; `docs` explains the rule to people — see
      docs: { title: Handlers stay thin }  #   Documenting a rule for people below
```

### Settings precedence & environment variables

Every top-level (session) setting resolves through one uniform chain — highest
wins:

```
CLI flag  >  LLMLINT_ env var  >  config file  >  built-in default
```

The env layer mirrors [oneharness](https://github.com/nickderobertis/oneharness)'s
`ONEHARNESS_` convention, so the two tools configure the same way — handy in CI and
containers where env vars are the natural knob. An env var name is its **setting
path uppercased**, with `.` → `_`, prefixed `LLMLINT_`. Booleans accept
`1`/`true`/`yes` or `0`/`false`/`no` (case-insensitive); a malformed value (a
non-numeric timeout, `history.max_runs=0`, a bad bool) is a clear exit-2 error named
to its variable, never a silent skip. An exported-but-empty variable counts as
unset.

| Setting | Env var | CLI flag | Notes |
|---|---|---|---|
| `files.include` | `LLMLINT_FILES_INCLUDE` | — | `PATH`-separated globs (`:`/`;`); **replaces** the config include set (positional `FILES` are not a layer here — they **intersect** the winning set, see below) |
| `files.exclude` | `LLMLINT_FILES_EXCLUDE` | `--exclude` (repeatable) | `PATH`-separated globs; **adds to** the config exclude denylist (never replaces it) |
| `oneharness.model` | `LLMLINT_ONEHARNESS_MODEL` | `--model` | default judge model |
| `oneharness.timeout` | `LLMLINT_ONEHARNESS_TIMEOUT` | `--timeout` | seconds, ≥ 1 |
| `oneharness.schema_max_retries` | `LLMLINT_ONEHARNESS_SCHEMA_MAX_RETRIES` | `--schema-max-retries` | |
| `oneharness.config` | `LLMLINT_ONEHARNESS_CONFIG` | `--oneharness-config` (repeatable) | layered list of paths; `PATH`-separated in the env var; **layers above** the config's files, with the flags on top (see [oneharness passthrough](#oneharness-passthrough)) |
| `oneharness.bin` | `LLMLINT_ONEHARNESS_BIN` | `--oneharness-bin` | path |
| `prompt_template` | `LLMLINT_PROMPT_TEMPLATE` | `--prompt-template` | path to a template file |
| `rationales` | `LLMLINT_RATIONALES` | `--rationales` / `--no-rationales` | bool |
| `rationale_placeholder_pattern` | `LLMLINT_RATIONALE_PLACEHOLDER_PATTERN` | — | regular expression; built-in default when unset, `""` (config only) turns it off (see [Placeholder rationales](#placeholder-rationales)) |
| `diff_base` | `LLMLINT_DIFF_BASE` | `--diff-base` | any git revision/range |
| `max_prompt_chars` | `LLMLINT_MAX_PROMPT_CHARS` | `--max-prompt-chars` | ≥ 1; default 1,000,000 (see [Batching](#batching)) |
| `unknown_rule_ignores` | `LLMLINT_UNKNOWN_RULE_IGNORES` | `--unknown-rule-ignores` (`lint`) | `error` (default) or `warn` (see [Ignore directives](#ignore-directives)) |
| `history.enabled` | `LLMLINT_HISTORY_ENABLED` | `--history` / `--no-history` | bool; supersedes the legacy `LLMLINT_NO_HISTORY=1` off-switch |
| `history.max_runs` | `LLMLINT_HISTORY_MAX_RUNS` | `--history-max-runs` | ≥ 1, or `none` (default) for every run |
| `history.diffs` | `LLMLINT_HISTORY_DIFFS` | `--history-diffs` / `--no-history-diffs` | bool; whether a judged diff's text is kept |
| `history.dir` | `LLMLINT_HISTORY_DIR` | `--history-dir` (`--dir` on `llmlint history`) | path |
| `history.discovery` | `LLMLINT_HISTORY_DISCOVERY` | `--discovery` (repeatable) / `--no-discovery` on `llmlint history` | a JSON list of entries in the variable, one entry per flag; each layer replaces the whole list; user-level config only (see [History from somewhere else](#history-from-somewhere-else)) |
| — (run labels; no config key) | `LLMLINT_LABELS` | `--label KEY=VALUE` (repeatable) | comma-separated `KEY=VALUE` entries, each trimmed; `--label` overrides the same key (see [Labelling runs](#labelling-runs)) |

The env layer applies **process-wide**, after the nearest-wins config merge — it
tunes the effective run, not any one directory's config. Two list-valued settings
merge rather than replace wholesale: `files.include` is a **selection** (the
highest layer that sets it wins — the env globs, else the config), while
`files.exclude` is a **denylist** whose layers **accumulate**
(config ∪ env ∪ `--exclude`) so a per-run override never silently drops a config
safety exclude. Positional `FILES` sit outside this chain: they **intersect**
whichever include set wins, and each rule's own `files` too (see
[Commands & exit codes](#commands--exit-codes)). Only `version` stays config-only. A value that came from an env var
is reported as `env:<VAR>` by [`llmlint config --sources` and `llmlint
where`](#finding-where-something-is-defined) (query the sub-fields precisely, e.g.
`llmlint where files.exclude`), so "where does this come from" stays honest.

### Nested & per-directory configs

Configs **nest** — discovery walks both up from the working directory and down
into its subtree, merging every `llmlint.yml` it finds. This lets you layer a
user-level config, a project config, and per-area configs that live next to the
code they govern, with no extra wiring.

```
~/.llmlint.yml                 # user-level defaults (model, rationales…)
my-project/
├── llmlint.yml                # project rules + settings  (run from here)
├── backend/
│   └── llmlint.yml            # rules for backend/**, globs rooted at backend/
│       #   files: { include: ["**/*.py"] }
│       #   rules: [{ name: no_print_debugging, … }]
└── frontend/
    └── llmlint.yml            # rules for frontend/**, globs rooted at frontend/
        #   files: { include: ["**/*.ts"] }
        #   rules: [{ name: no_inline_styles, … }]
```

Running `llmlint` from `my-project/` evaluates **all** of these together:

- `no_print_debugging` runs only on `backend/**/*.py`, and `no_inline_styles`
  only on `frontend/**/*.ts` — each subtree config's `files` globs are **rooted
  at its own directory**, so `**/*.py` under `backend/llmlint.yml` means
  `backend/**/*.py`, never a stray `.py` elsewhere.
- The project's own rules and settings apply across the whole run; a more-local
  config **wins** each setting and can `override` a rule from a config above it.
- **Session settings** (model, timeout, prompt template, rationales) come from
  the working directory and up — a subtree config scopes *rules*, it doesn't
  retune the whole run. Run from `my-project/backend/` instead and that config
  becomes the most-local one, layering under the project and user configs.

Passing **explicit files** (`llmlint backend/svc.py`) narrows this to just the
configs that govern those files: a subtree config is consulted only when a passed
file lives under it, and each rule judges only the passed files inside its own
directory. So `llmlint backend/svc.py` never loads `frontend/llmlint.yml` (nor
fetches its plugins, nor collides with a rule it happens to share a name with) —
you get exactly the rules that apply to what you asked to lint.

A **rule set included from several subtree configs** (each listing the same file
under `plugins:`, directly or through another plugin) applies in every one of
them: under each including subtree, with that subtree's own `files` globs and
exclusions rooted there, exactly as when that subtree is linted alone, and
nowhere else. It is still one rule, judged once over all of those files and
reported once, and an ignore directive naming it works in any of those subtrees.
An `override: true` of it extends that one merged rule wherever it applies, not
only in the overriding config's subtree. Two *different* files declaring the same
rule name is still the `duplicate rule name` error.

Use `llmlint config` to see the merged result and `llmlint config --sources`
(or `llmlint where rules.<name>`) to trace any rule, agent, or setting back to
the exact file it came from. To bypass discovery entirely, pass explicit
configs with `-c/--config` (repeatable) — that roots every glob at the working
directory with no cascade.

### Writing good rules

- **Phrase each rule as a positive invariant.** `holds = true` means the code
  complies; `holds = false` is a violation that llmlint reports and fails on.
- **Make the verdict unambiguous.** Often a plain statement of the property is
  enough — `every public item has a doc comment` already says what passes and,
  by negation, what fails; there's no need to bolt on a "false when…" clause that
  only restates the inverse. Spell out the violating case *only* when it carries
  meaningful detail — concrete examples, easily-confused edge cases — that the
  positive statement leaves unclear. When you do, say `false when <condition>`:
  the judge is choosing between `true` and `false`, so naming the failing case in
  prose ("…is a violation", "…is not allowed", "…should be avoided") makes it
  infer which side of that choice your clause lands on. Keep the two conditions
  mutually exclusive. The bundled config-lint plugin (the `config_lint.yml` URL above)
  lints your config for exactly this, plus descriptive (non-placeholder) names
  that match what each rule checks.
- **Names** are unique, terse, and descriptive (`^[A-Za-z][A-Za-z0-9_]*$`); they
  become the JSON keys of the structured output.
- **Scope a rule by file type or location with `files`, not `relevance`.** When a
  rule applies only to files you can name by path — a file type (`*.py`) or a
  location (`src/**`) — put that subset in the rule's `files` globs. A path scope
  is deterministic and costs no judge tokens, and it keeps the verdict about the
  property, not about applicability. Reserve `relevance` for conditions on a
  file's content or changes that a glob can't express.
- **Scope a rule to the changes it applies to with `relevance`** (see below)
  instead of bolting "…or not applicable" onto the description — that keeps the
  true/false outcome clean and lets llmlint tell "didn't apply" apart from "true".
- **Don't restate in the `description` what the scope already excludes.** Once a
  rule is scoped by `files` or `relevance`, its `description` should speak only to
  the situations it actually evaluates — a rule scoped to `*.py` needn't say "for
  Python files", and one gated by `relevance` needn't repeat that condition. The
  excluded case never reaches the judge, so the extra clause only spends tokens
  and blurs the verdict. config-lint checks this too.
- **Let `relevance` say *when* to judge, never *how it comes out*.** A relevance
  condition narrow enough to decide the outcome has become the check: gate
  `every function has a docstring` on `the file defines a function with no
  docstring` and every file the rule reaches fails, while gating it on `the file
  defines only documented functions` makes it always pass. Either way the judge
  has nothing left to decide and the rule reports nothing you didn't already
  encode. Keep the property in the `description` and leave `relevance` a scope
  that admits both passing and failing files. config-lint checks this too.
- **Keep each `description` and `relevance` concise.** A judge call batches an
  agent's rules into one prompt, so tokens one bloated rule spends dilute every
  other rule in that batch. State the invariant in the fewest words that keep it
  unambiguous; add length only when it buys clarity (concrete examples, tricky
  edge cases). config-lint checks this too.
- **A `description` holds only what decides the verdict.** The property, the
  examples, edge cases and `false when` detail it needs to be unambiguous, and
  any direction to the judge on how to investigate — nothing for whoever acts on
  a finding. Leave remediation (what to change),
  suppression (how or when to write an `llmlint: ignore`), provenance (where the
  rule came from) and rationale (why it matters) to YAML comments beside the
  rule and to the person or agent fixing the finding: the judge reads every
  description on every call, and none of that changes its answer. A clause that
  changes which files pass or fail is part of the verdict, however it is worded.
  config-lint checks this too.

### The prompt template

llmlint renders the judge's system prompt from a
[minijinja](https://docs.rs/minijinja) (Jinja2-style) template. The bundled
default lives in [`assets/default_template.md`](assets/default_template.md); embed
a copy to customize with `llmlint init --with-template`, or set `prompt_template`
yourself. The top-level `prompt_template` *replaces* the master template; an
agent's `prompt_template` is **appended** to it before rendering, so reviewer
context you add per-agent sees the same variables.

These variables are in scope when a template renders:

| Variable | Type | Description |
| --- | --- | --- |
| `files` | list of strings | The target file paths for this run — relative to the working directory, always forward-slashed (so a Windows run reads the same as Linux/macOS). |
| `rules` | list of objects | The rules in this batch. Each has `.name` (the identifier, also the JSON key in the structured output), `.description` (the invariant to judge), `.rationale` (whether this rule wants a justification), `.relevance` (the relevance condition string, or unset for an always-evaluated rule), `.require_line_attribution` (whether every violation must cite a `file` + `line`), and `.files` (the subset of `files` this rule applies to). |
| `file_rules` | list of objects | Per-file applicability — one entry per target file, in the same order as `files`. Each has `.file` (the path), `.mode` (`"include"` or `"exclude"`), `.rules` (the rule names to apply or, when `mode == "exclude"`, to skip — whichever list is shorter), `.diff` (that file's unified diff (which may be a rename diff), present only under `--diff` when the file changed), and `.part` (`{index, of}`, present only when `.diff` is one part of a diff split to fit `max_prompt_chars`). A file judged in parts of its content (without `--diff`) needs nothing from the template: llmlint appends each part's lines and the instruction to judge only them to whatever the template renders. The default template's "Target files" section is built from this. |
| `diffs` | list of objects | Per-file changed-line diffs — one entry per *changed* file, present only under `--diff` (empty otherwise). Each has `.file` (matching its entry in `files`) and `.diff` (the unified diff text, which may be a rename diff). Under `--diff` `files` is itself narrowed to the changed files, so there is one diff per target. The default template inlines these per file via `file_rules`; kept separately for custom templates. |
| `rationales` | bool | True when any rule in this batch wants a rationale — gate the rationale guidance on it. |
| `relevance` | bool | True when any rule in this batch carries a relevance condition — gate the relevance guidance on it. |
| `line_attribution` | bool | True when any rule in this batch requires line attribution — gate the line-attribution guidance on it. |

```jinja
## Target files
{% for f in files %}- {{ f }}
{% endfor %}
## Rules to evaluate
{% for r in rules %}### {{ r.name }}

{{ r.description }}
{% endfor %}
```

`{{ }}` and the `string` and `join` filters write a boolean and none in lowercase, as
`true`, `false` and `none`, inside a list or a map too, and `tojson` writes JSON.
llmlint renders with minijinja 2.24 or later, where llmlint up to 0.4.29 used 2.21, and
takes what else that changed:

- Anywhere else a value becomes text, it is `True`, `False` or `None`: joined with `~`
  (write `{{ "on=" ~ rationales|string }}` for lowercase), sought in a string with `in`,
  or through another filter such as `replace`, `format` or `pprint`.
- What a loop's body sets is forgotten at the loop's next turn; keep it in a `namespace()`.
- A string marked `safe` stays so through the string filters, under `{% autoescape true %}`.
- `split` gives a list, with a length, and `%.3s` in `format` counts characters, not bytes.
- Text repeated (`"x" * n`) past 100,000,000 bytes is an error.

A run is one `(agent, file set, judge)` batch, so `rules` is that batch's slice
(see `batch_size`), not necessarily every rule in the config.

### Rationales

By default each judge must justify every verdict with a short **rationale**. The
structured output for each rule is ordered deliberately — the judge echoes the
rule **name**, writes the **rationale**, then commits to the **result**
(`holds` + any `violations`):

```jsonc
{
  "no_inline_sql": {
    "name": "no_inline_sql",                       // 1. anchor on the rule
    "rationale": "raw SQL built inline in db.rs:42, not via the query layer",  // 2. reason
    "holds": false,                                // 3. conclude
    "violations": [{ "file": "src/db.rs", "line": 42, "message": "inline SQL" }]
  }
}
```

Reasoning *before* concluding (and naming the rule first) keeps each verdict
consistent and targeted — it leans on the model's next-token prediction so the
`holds` follows from the evidence just written, not the other way round. Beyond
that, rationales buy you:

- **Auditability** — a durable record of *why* each verdict landed, carried in
  `--format json` for every rule (pass or fail).
- **Debugging** — when a verdict looks wrong, you see the judge's reasoning, not
  just a bare pass/fail.
- **Reliability** — verdicts are measurably steadier when the judge must commit
  to evidence first.

The cost is **extra output tokens on every request**. Turn rationales off to
save tokens:

```yaml
rationales: false            # session-wide default (CLI --no-rationales overrides it)

rules:
  - name: handlers_delegate_to_services
    description: ...
    rationale: true           # …but keep them for this high-stakes rule
```

Precedence, lowest to highest: the session default `rationales` (default `true`)
→ a per-rule `rationale` → the `--rationales` / `--no-rationales` CLI flags
(which set the session default for the run; a per-rule `rationale` still wins).
In the human report, a rule's rationale is shown for every **failure** by
default, and for **every evaluated rule** at `-v`. The default prompt template
asks for rationales that are terse and pithy — the fewest tokens that still cite
the evidence — so the token cost stays small. See
[Cost vs performance](#cost-vs-performance-token-usage) to trade it for a cheaper run.

#### Placeholder rationales

A rationale that is only placeholder text — `duplicate placeholder`, `TODO`,
`N/A` — is no judgment, so llmlint never counts it as a verdict. The schema
oneharness validates each answer against refuses a rationale matching
`rationale_placeholder_pattern`, and its description tells the judge a
placeholder is refused. oneharness re-asks the judge with the rejection, up to
`oneharness.schema_max_retries` times; a judge that keeps answering with a
placeholder ends as a judge error ("failed schema validation", exit 2), never a
pass.

```yaml
# Widen the default to your judges' own placeholders (anchor it yourself)…
rationale_placeholder_pattern: '^\s*([Ww][Ii][Pp]|see above|placeholder)?\s*$'
# …or turn the check off.
rationale_placeholder_pattern: ""
```

- **What it is checked against**: the `rationale` of every rule that requests
  one; a rule with rationales off, and a violation's `message`, are not checked.
- **The pattern** is a JSON Schema `pattern`: an ECMA-262 regular expression
  **searched, not anchored**, within the rationale — anchor it with `^`/`$`. An
  invalid one stops `lint`, `validate` and `config` with exit 2 before any
  judge is called.
- **The default** (unset) refuses a rationale that is only whitespace, or only
  `placeholder`, `duplicate placeholder`, `todo`, `tbd`, `n/a` or `...`, in any
  letter case and with any surrounding whitespace. A sentence that merely uses
  one of those words ("No TODO comments remain.") is a real rationale.
- **`""` turns it off.** `LLMLINT_RATIONALE_PLACEHOLDER_PATTERN` replaces the
  config's pattern, but an empty variable counts as unset, so turn the check off
  in a config.

For a **multi-judge** rule (`judges: N`), the report and `--format json` show
**each judge's** result and rationale, not just one representative — so you can
see exactly where the judges agreed or split:

![llmlint's multi-judge report: a FAIL headed "1/3 judges held" with each judge's held/violated line and rationale, then the pinned violation](docs/screenshots/multi-judge.svg)

### Relevance

Not every rule applies to every change. Rather than make each `description`
carry its own "…or not applicable" escape hatch — which muddies the true/false
outcome and hides *why* a rule passed — declare when a rule should be evaluated
with **`relevance`**:

```yaml
rules:
  # Always evaluated (the default). The judge may not opt out.
  - name: public_items_are_documented
    description: ...
    # relevance: true            # implicit

  # Never evaluated — disabled deterministically, with no judge call.
  - name: legacy_only_check
    description: ...
    relevance: false

  # Conditionally evaluated. The judge decides whether the condition holds for
  # the change *before* the verdict; if it doesn't, the rule is "not relevant".
  - name: errors_are_contextualized
    description: |
      TRUE when every returned error adds context about the operation that
      failed. FALSE when an error is propagated with no added context.
    relevance: the change adds or modifies error handling
```

For a conditional rule the structured output gains a `relevant` boolean, decided
before the verdict — so a not-applicable rule is distinguishable from a true one:

```jsonc
// Not relevant: the object ends after `relevant`; the rationale explains why.
{ "errors_are_contextualized": {
    "name": "errors_are_contextualized",
    "rationale": "the change only renames a struct field; no error handling touched",
    "relevant": false } }

// Relevant: proceed to the verdict as usual.
{ "errors_are_contextualized": {
    "name": "errors_are_contextualized",
    "rationale": "every `?` propagation wraps with `.context(...)`",
    "relevant": true,
    "holds": true } }
```

A **not-relevant** rule is neither a pass nor a violation — it never fails the
build. The human report counts it in a `… not relevant` summary segment and, at
`-v`, itemizes it as a dim `N/A <rule> (not relevant)` line with the reason;
`--format json` carries `"outcome": "not_relevant"` and a `not_relevant` summary
count. For a multi-judge rule, relevance is decided by majority first, then the
verdict is tallied over the judges that found it relevant.

### Documenting a rule for people

A `description` is written for a judge. What you would tell a person — a title, why
the rule exists, an example — goes beside it in **`metadata.docs`**, so that a site
or an editor explains exactly the rule that is checked. It is ESLint's `meta.docs`
for an llmlint rule:

```yaml
rules:
  - name: errors_have_context
    description: |
      TRUE when every logged error names the operation that failed.
      FALSE when one is logged with no operation.
    metadata:
      docs:                       # any keys, holding any JSON values
        title: Say what failed
        summary: A bare "error" sends the next person hunting.
        examples:
          - { before: 'log("error")', after: 'log("saving the order failed")' }
```

- **llmlint gives it no meaning.** No key is required, reserved or checked: agree on
  them with whatever reads them. `docs` is the only key `metadata` takes; any other
  is an error, which keeps the rest of the name free for later.
- **Editing it changes no verdict.** No judge sees it, and neither a rule's `digest`
  nor `llmlint fingerprint` covers it, so a cached verdict still stands and the
  rule's history shows no new version. (A new `version:` on the config or plugin
  around it does change the fingerprint, whatever the edit was.)
- **It comes back as written**, as the rule's `metadata`, from
  `llmlint rules --all --format json`, `llmlint config`, the rules
  [history](#results-logging--history) keeps with each run, and the
  [SDKs](#from-typescript-python-and-rust). A rule without docs has no `metadata` there.
- **An [`override`](#plugins-shared-rule-sets)** that sets `metadata.docs` replaces
  the base rule's docs whole; one that does not keeps them.

### Ignore directives

Suppress a rule at a specific place with an inline comment in the target file —
the same idea as `# noqa` / `// eslint-disable`, but **strict**: a directive must
name the specific rule(s) and give a reason.

```rust
let q = format!("SELECT * FROM users WHERE id = {id}"); // llmlint: ignore[no_inline_sql] one-off migration, not user-facing
```

```python
# llmlint: ignore-file[public_items_are_documented] generated stubs, documented upstream
```

```rust
// llmlint: ignore-block[no_inline_sql] legacy query layer, migration tracked in JIRA-42
fn legacy_queries() { /* … */ }
// llmlint: ignore-end[no_inline_sql]
```

- `llmlint: ignore[rule, ...] <reason>` is **line-scoped** — it covers the line it
  sits on (a trailing comment) or the line right below it (a comment on its own line).
- `llmlint: ignore-file[rule, ...] <reason>` is **file-scoped** — it covers the
  whole file.
- `llmlint: ignore-block[rule, ...] <reason>` … `llmlint: ignore-end[rule, ...]` is
  **block-scoped** — it covers every line between the open and its matching close.
  The closing `ignore-end` names the same rule(s) and needs no reason. Blocks track
  each rule independently, so rules opened together may be closed at different points
  and blocks for different rules may overlap.

Use whatever comment syntax the file's language uses (`//`, `#`, `/* … */`, `<!-- … -->`);
llmlint keys off the reserved `llmlint: ignore` / `llmlint: ignore-file` /
`llmlint: ignore-block` / `llmlint: ignore-end` prefix.

**Two layers, by design.** llmlint deterministically validates each directive's
*structure* before any judge runs — it must name **specific, configured** rule(s)
and carry a **reason** (except `ignore-end`, which only closes a block). A directive
with no brackets, an empty list, an unknown or misspelled rule, or no reason is a
hard `file:line:` error (exit 2), so a typo fails loudly instead of silently
suppressing nothing. Block pairing is checked too: an unclosed `ignore-block`, an
`ignore-end` with no open block, or re-opening a rule already open is a hard error.
*Honoring* a well-formed directive is llmlint's own job, done deterministically:

- A **file-scoped `ignore-file`** is honored *before the judge runs* — the file is
  dropped from that rule's review entirely, so it's never sent to the model (nor
  paid for in tokens). When it covers a rule's only file, the rule is reported
  **ignored** (a reasoned exemption, distinct from a skip; exit 0) and no judge
  runs at all. See [`--plan-only`](#batching) to preview exactly which files and
  rules a run drops.
- **Line- and block-scoped** ignores are honored *after* the judge answers: a
  violation inside the covered line/span is dropped (flipping a fail to a pass when
  it was the only basis).

The default prompt still documents the line/block forms so the judge's own verdict
reads true, but a custom `prompt_template` can omit the ignore guidance without
changing behavior — llmlint enforces it either way. Because the prefix is
reserved, a *linted* file that merely documents the feature must use real rule
names or avoid the literal `llmlint: ignore[…]` form.

**Judging code written under other rules.** `lint --unknown-rule-ignores warn`
(or `unknown_rule_ignores: warn`, or `LLMLINT_UNKNOWN_RULE_IGNORES=warn`) relaxes
only the unknown-rule check, for judging code whose directives name rules the
loaded configs no longer declare, such as an old commit under today's rules (what
[llmlint-test](llmlint-test/README.md) does). Such a directive then suppresses
nothing and does not fail the run; it is named on stderr, and the `--format json`
report lists it in its top-level `warnings` array (always present, empty when
there is nothing to report):

```json
"warnings": [
  {"kind": "unknown-rule-ignore", "path": "src/db.rs", "line": 12, "rule": "renamed_rule"}
]
```

Every other structural problem still fails the run. `error`, the default, is the
behavior above.

This structural check is **deterministic and free** — no model call — so it is
also exposed as its own command, [`llmlint check-ignores`](#commands--exit-codes).
Run it in your tight, fast linter loop (next to `cargo fmt` / `clippy`, in a
pre-commit hook, or as a quick CI step), where it catches a typo'd or
reason-less directive in milliseconds. The full `llmlint` run performs the same
check as a pre-flight, so the two never disagree — `check-ignores` just gives you
the fast feedback without waiting on (or paying for) a judge.

### Batching

Model calls are the slow, paid part, so llmlint packs rules into as few as it can.
Rules group **by agent**, then split into batches of at most `batch_size`
(default 20) — one `oneharness run` per batch, over the union of its files, each
rule scoped to its own files in the prompt. Multi-judge rules fan out per judge
(judge `j` runs the rules with `judges >= j`). Fewer, fuller batches, fewer
round-trips. Files a rule wholly `ignore-file`s are dropped from its scope first,
so an ignored file never bloats a batch.

Within that fixed batch count, rules are assigned to **minimize token cost**, in
priority order: first the tokens *billed* (a file's content is re-billed in every
batch it lands in, so rules that share files are grouped to pay it once), then each
rule's *prompt size* (a rule is judged against its whole batch's files, so the
batcher keeps heavy-file batches small — parking a wide-scope rule with as few
others as possible). Because the number of calls is fixed, the second goal is free:
it never adds a call or costs a token, it just gives each rule a more focused prompt
(better judgment). File weights are estimated from file size, so one large file
counts for more than several small ones. `--plan-only` shows both numbers and what
grouping saved versus the naive order-based layout.

Agents are also an **isolation boundary**: rules in different agents are never
batched together, even when their harness/model/template are identical. If two
rules interfere when judged in the same prompt, put them in separate agents (or set
an agent's `batch_size: 1` to judge its rules one at a time).

Every prompt is also **bounded in size**. `max_prompt_chars` (default 1,000,000
characters, under codex's 1,048,576-character turn limit; `--max-prompt-chars N`
for one run) caps what any one judge call is handed — the rendered template, its
rules, and the files with their diffs. A batch whose prompt would be larger is
split across more judge calls, by its files, each call carrying the rules that
apply to its files: every rule still judges every file it selects exactly once,
and a rule whose files span several calls gets one vote from them (it holds only
if it holds in each). A single file whose own prompt is over the bound — a large
regenerated file under `--diff` — is judged **in parts**: its diff is split at hunk
boundaries (and inside a hunk, at line boundaries, only when that hunk alone is
over the bound) into the fewest consecutive parts that each fit, every part
carrying the file's header, true line numbers, and a note telling the judge which
part it is. The parts are one vote: the file fails a rule when any part fails it
and passes when every part passes. The same file, rules and bound always split the
same way. Without `--diff` a prompt carries file paths, not contents — the judge
reads each file whole with its own tools — so a file whose content beside its
prompt would be over the bound is judged in parts of its content instead: each
part inlines the longest run of the file's lines that fits, every line prefixed
with its real line number, and the judge reviews only those lines. llmlint
appends that part and its instructions to the prompt itself, so it reaches the
judge whatever `prompt_template` renders. A file that
fits is still named, not inlined. Only a file that cannot fit even one diff or
content line beside the prompt's fixed overhead is never sent: it is an errored
result (exit `2`) naming the file, its prompt size and the bound, with the
remedy — exclude the file if it is generated, split the change, or raise
`max_prompt_chars` — instead of the opaque "no JSON value could be extracted" a
harness returns for an overflowing turn.

Run **`llmlint lint --plan-only`** to see how a run would batch — agents, judge
indices, each batch's rules and file union, any split to fit `max_prompt_chars`
(each call's rules, files and prompt size), and any files excluded as ignored —
without calling a model or writing history. The same plan is appended to the
report at `-v`, included in `--format json` under `plan`, and saved with each
history record.

### Judges and voting

`judges: N` runs a rule through `N` independent judges and takes the **majority**
verdict. `N` must be **odd** (1, 3, 5, …) so the vote can't tie — an even count is
a config error. Only rules that opt in pay the extra cost: judge 1 runs all rules,
judge 2 only the rules with `judges >= 2`, and so on.

### Cost vs performance (token usage)

Defaults favor **judgment quality** over cost: rationales on, a thorough prompt,
every file read in full. Trade some back for fewer tokens, roughly by impact:

- **`judges`** — each extra judge is a full extra pass ([Judges](#judges-and-voting)).
  Keep it at 1 except for high-stakes rules.
- **`rationales: false`** — drops the per-verdict justification, output tokens on
  *every* rule ([Rationales](#rationales)). Re-enable `rationale: true` per rule;
  `--no-rationales` for one run.
- **Fewer agents, bigger `batch_size`** — every batch re-sends the prompt and
  re-reads its files ([Batching](#batching)). Merge rules onto one agent; split
  only for a different harness, model, or reviewer context.
- **Read less** — narrow `files.include`/`exclude`; `--diff` reviews only the
  changed files (skipping unchanged ones with no model call) and only their
  changed lines; `FILES`/`--rule`/`--agent` lint a subset.
- **`require_line_attribution`** off unless you need pinned locations — on can
  trigger localize re-prompts.
- **`oneharness.schema_max_retries`** — caps re-asks on a schema-invalid answer.
- **`model`** — dollars, not tokens: a cheaper model per agent or run.

`llmlint check-ignores` spends no tokens at all.

### Results logging & history

The terminal report is deliberately terse — failing rules and a summary. But the
full results (every rule's verdict, votes, per-judge breakdown, violations, and
rationales) are worth keeping. **Results logging is on by default:** each
`lint`/`lint-config` run is also written to disk as one JSON record under an
auto-generated, time-sortable id, and the run prints that id on stderr:

```console
$ llmlint
FAIL no_inline_sql
     src/db.rs:12: inline SQL

2 rules: 1 passed, 1 failed, 0 skipped
See full results with `llmlint history 20260704T153000Z-0001a2b3-5f0c2d9e71b84a6603cd19fe`
```

Inspect what was logged with `llmlint history`:

```console
llmlint history                       # list recent runs (most recent first)
llmlint history latest                # full results of the most recent run
llmlint history <id>                  # full results of a specific run
llmlint history <id> --status fail    # only the failing rules
llmlint history <id> --rule my_rule   # only one rule
llmlint history <id> --path           # just the JSON record's path (for scripting)
llmlint history <id> --format json    # the raw record
llmlint history --format json         # a JSON array of run summaries
llmlint history --label session=abc   # only runs carrying that label (see below)
```

#### What is kept, and where

Everything stays on your machine, in the platform's per-user **data** directory
(`~/.local/share/llmlint/history` on Linux and macOS,
`%LOCALAPPDATA%\llmlint\data\history` on Windows; `$XDG_DATA_HOME` is honored),
in files only your account can read (on Windows, a directory you choose passes on
its own permissions instead). llmlint sends none of it anywhere. For each
run it keeps:

- how every rule came out, with votes, rationales and violations;
- the repository (from `origin`, with any credential removed), the directory and
  the commit;
- for a `--diff` run, the base, the head, the files and **the text of the diff
  judged, which is your source code**;
- every rule its configs declare, selected or not, with its text, file, line and
  version;
- which oneharness session judged which rules, when oneharness's own history is
  on. The transcripts stay in oneharness's store: llmlint copies none, and never
  turns that history on;
- the labels in `LLMLINT_LABELS`, `--label` and `ONEHARNESS_HISTORY_LABELS`.

**Every run is kept until you remove it.** A run takes up to about 100 KB, mostly
its diff; rule texts and equal diffs are stored once.

```yaml
history:
  enabled: true          # false records nothing
  diffs: true            # false keeps which files changed, and not their text
  max_runs: none         # or a number: each repository keeps its newest that many
  dir: /path/to/history  # where; an absolute path is clearest
```

```console
llmlint --no-history                          # record nothing of this run
llmlint --no-history-diffs                    # keep no source text of this run
llmlint history usage                         # how much space it takes, and whose runs
llmlint history prune --before 2026-01-01     # say what that would remove
llmlint history prune --before 2026-01-01 --yes
llmlint history prune --keep 100 --repository github.com/acme/billing --yes
llmlint history prune --run <id> --yes        # one run; already gone is no error
```

`--keep N` keeps the newest N of each repository. A run outside a hosted
repository counts with the others from its directory. Each setting follows the
uniform [flag, environment, config chain](#settings-precedence--environment-variables),
and like the other top-level settings `history` is a cwd-and-up **session
setting** (a subtree config never retunes it) that traces through `llmlint config
--sources` / `llmlint where history.dir`. `lint-config` reads it from the same
configs, their plugins aside.

An llmlint older than this layout can share the directory. It neither lists nor
deletes the runs kept here, and its own are copied in by the next run, shown as
`outcomes-only`: what it never recorded is not guessed.

**A directory is a whole history.** `lint --history-dir DIR` records into one of
your choosing, `llmlint history <question> --dir DIR` asks it, and nothing in one
shows in another. Where a newer llmlint has moved a history to a form this one
cannot read, every command says which version can, and changes nothing.

#### Asking about rules and runs

```console
llmlint rules --all                      # every rule in force here, with its file and line
llmlint history overview                 # each repository: runs, rules, how many are failing
llmlint history runs --outcome fail      # the runs in which something failed
llmlint history run <id>                 # one run: its change, every rule, how each came out
llmlint history diff <id>                # the change it judged, as it was judged
llmlint history conversation <id> 0      # the transcript behind a verdict
llmlint history rules --sort failed      # every rule, the most often failed first
llmlint history rule my_rule             # when it was judged, on what, and how it came out
```

A rule is the file that declares it and its name, so repositories that use one
[shared rule set](#plugins-shared-rule-sets) share its history, whether they read
it from its address or from a checkout, and two repositories' own rules of one name
stay apart. `history rule` takes a name where one rule has it, and otherwise lists
the ids to choose from. Changing a rule's text or its `relevance` condition starts
a new wording, and each evaluation names the one it was judged by.

- **Counts and runs cover the last 90 days** unless `--since` or `--until` gives
  dates (`2026-07-05` or `2026-07-05T14:22:10Z`, in UTC). Every rule and repository
  ever recorded stays listed.
- **"2 of 8 failed" counts passed and failed only.** Evaluations count all six
  outcomes: passed, failed, not relevant, skipped, ignored, errored.
- **Filters**, where they apply: `--repository`, `--source`, `--rule`, `--outcome`,
  `--label` (the run's labels and the harness's), `--session`, `--search`. A list
  gives 100 rows; `--limit` gives more, and `--cursor` continues from a page's
  `next_cursor`.
- **`--format json`** prints the question's document, whose schema `llmlint schema`
  prints: `history overview` prints `history-overview`, `history runs`
  `history-list`, and the others `history-` and their own name.
- **Links** to rules, commits and comparisons come from
  [onevcs](https://github.com/nickderobertis/onevcs) 0.80.0 or later, when it is on
  `PATH`. Without it every `url` is `null`, the rest of the answer is whole, and the
  text output says why.
- **A conversation** is read with `oneharness history show`. One that cannot be
  read is still an answer (exit 0) that says which: `not-recorded` (oneharness's
  history was off), `missing` (its file is gone) or `unreadable`.

`lint --format json` gives the recorded run's id as `history_id`.

#### In a browser

```sh
pip install llmlint-ui-cli
llmlint-ui serve
```

opens the same history as a page: every rule with its source and how it has fared, every
run with its diff, and the conversation behind each verdict, across all your repositories.
It is a package of its own, which llmlint does not bring; its
[README](llmlint-ui/README.md) also covers mounting its API in your own server and using its
React components.

#### From TypeScript, Python and Rust

Every question above, and `llmlint rules --all`, is a typed function too:

| Question | [`@llmlint/sdk`](sdks/typescript/README.md) | [`llmlint-sdk`](sdks/python/README.md) |
| --- | --- | --- |
| a directory's rules | `ruleSet` | `rule_set` |
| repositories | `historyOverview` | `history_overview` |
| runs, one run, its diff | `historyRuns`, `historyRun`, `historyDiff` | `history_runs`, `history_run`, `history_diff` |
| a verdict's transcript | `historyConversation` | `history_conversation` |
| rules, one rule | `historyRules`, `historyRule` | `history_rules`, `history_rule` |
| asking discovery plugins for what is new | `historyRefresh` | `history_refresh` |
| space used, removing runs | `historyUsage`, `historyPrune` | `history_usage`, `history_prune` |

`npm install @llmlint/sdk` or `pip install llmlint-sdk`. Each function runs the
installed `llmlint` (an explicit `program`, else `LLMLINT_BIN`, else the one
installed beside it, else `PATH`), takes the command's flags by name, and gives the
document `--format json` prints. From Rust, the same questions are the methods of
`llmlint::history::History`.

#### History from somewhere else

A **discovery plugin** is a program, in any language, that supplies runs and rules
kept somewhere other than this machine: a build server, a colleague's laptop, a
shared store. (A plain [plugin](#plugins-shared-rule-sets) is something else, a
shared rule set.) With one registered, every question above covers this machine's
history and the plugin's together. With none, nothing changes.

Register it in the user-level config, `.llmlint.yml` in your home directory. This
one is [tests/discovery-plugin](tests/discovery-plugin/plugin.mjs) in this
repository, which gives the made-up documents of a folder:

```yaml
history:
  discovery:
    - name: other-machine
      command: ["bun", "/path/to/llmlint/tests/discovery-plugin/plugin.mjs", "/path/to/llmlint/tests/discovery-plugin/documents"]
```

```console
llmlint history refresh
llmlint history runs --discovered-by other-machine --since 2026-06-01
llmlint history rules --discovered-by other-machine
llmlint history conversation 20260603T101112Z-0a1b2c3d-00112233445566778899aabb 0
```

- **A question never waits for a plugin.** It answers from what was indexed when
  the plugin was last asked, and its text says when that was. `llmlint history
  refresh` asks for what is new, and `--refresh` on any question does so first. The
  text of a diff or a conversation is the exception: the plugin is asked for it
  each time.
- **`--discovered-by NAME`** keeps to one source; `local` is this machine.
- **A plugin that fails** hides nothing. What it gave before still shows, and
  `discovery` in each document (a line below the text) says what kind of failure
  it was.
- **One run is counted once**, however many sources give it: as `local`, else as
  the first plugin's registered. An id an older llmlint made can repeat between
  machines, so from a plugin it is `<plugin name>:<id>`. A plugin's own files are
  `<plugin name>:<path>` where this machine's are `local:<path>`.
- **Plugins are only read.** Limits, `usage`'s total and `prune` are about this
  machine's runs. Take an entry out of the config and what was indexed from it is
  deleted; leaving it out of one call by a flag or the variable deletes nothing.

An entry holds:

- `name`: lower-case letters, digits and dashes, and not `local`, `http`, `https`,
  `file` or a single letter, which its ids would be misread by.
- `command`: the program, by absolute path or as a name on `PATH`, and its
  arguments. No shell runs it, so nothing in it is expanded. It is started in your
  home directory.
- `env`: the names of the environment variables it may see, never their values. It
  sees no others but `PATH`, `HOME`, the locale and what the operating system
  needs. Where one named is not set the program is not started, and the variable is
  named.

`--discovery` and `LLMLINT_HISTORY_DISCOVERY` take the same entries as JSON, for one
call. `history.discovery` in any other config, a repository's or a shared rule set's,
is refused: a repository you clone must not name a program to run.

**Writing one.** The program is started once per request. It reads one JSON document
on standard input, writes one on standard output and exits 0. `llmlint schema
discovery-request` and `llmlint schema discovery-answer` print what they hold.

| Request | Answer |
| --- | --- |
| `{"schema_version": 1, "request": "discover", "cursor": null}` | `{"schema_version": 1, "runs": […], "rule_sets": […], "cursor": "…", "more": false}`: the runs since `cursor`, and rule sets whether or not any run was judged by them |
| `{"schema_version": 1, "request": "read", "run": "<id>", "what": "diff", "index": null}` | `{"schema_version": 1, "diff": {…}}`, a `history-diff` |
| the same with `"what": "conversation"` and an `index` | `{"schema_version": 1, "conversation": {…}}`, a `history-conversation` |
| any | `{"schema_version": 1, "error": {"kind": "auth", "retry_after_seconds": null}}`, `kind` being `config`, `auth`, `rate-limited` or `unavailable` |

- **`cursor` is yours.** llmlint keeps it with the answer it came in, hands it back
  next time, and reads nothing into it. A program that gives none is asked for
  everything each time. Say `more` when there is more to ask for at once, so that a
  slow store can be read in parts: each part is kept as it arrives.
- **A run is whole.** A `rule_set` declares each rule once, by an id made of its
  source's, `#` and its name; a run's outcomes, one to a rule, and its conversations
  are of rules its own declares, and an outcome names, by their place in the run's,
  conversations that judged its rule. An answer that breaks this is refused.
- **Limits.** A request has 30 seconds, and a refresh asks again while there is
  `more`, for 2 minutes in all; what is left is fetched by the next one. After its
  time the program, and everything it started, is ended. An answer over 64 MB is
  refused. An answer is indexed whole with its cursor, or not at all.
- **What was indexed stays**, also when the store it came from has since let it go.
  The text of a diff or a conversation is not indexed; once it is gone, answer with
  `"unavailable": "missing"` in the document.
- **What you write is data.** A path, directory or session in it is shown and never
  opened. Addresses are built from the repository, commit and path you give; one of
  your own is kept where none can be built, if it is `http` or `https`.
- **Nothing private is shown.** Your standard error is discarded and so is any
  message beside an error's `kind`, since either may hold a credential.
- **Versions.** Ignore members you do not know; llmlint does too. A new one is
  optional and has a stated default, and any other change raises `schema_version`.

From Rust, `History::with_discovery` takes typed entries, `History::refresh` asks
them, and `history.refreshed(None)?` does so before a question. Another program can use
the same machinery for documents of its own through `llmlint::discovery`.

#### Labelling runs

A caller that runs `llmlint` on its own behalf can tag a run so it can find
exactly that run again, even when other runs share the history directory:

```console
$ llmlint --label session=abc --label turn=3
See full results with `llmlint history 20260704T153000Z-0001a2b3-5f0c2d9e71b84a6603cd19fe` (labels: session=abc, turn=3)
$ llmlint history --label session=abc              # that session's runs, newest first
$ llmlint history latest --label session=abc --label turn=3
```

- **Giving labels:** `--label KEY=VALUE` on `lint` (repeatable), and/or
  `LLMLINT_LABELS` — comma-separated `KEY=VALUE` entries, each trimmed (unset or
  empty means none). The flag is the upper layer: it overrides the environment's
  value for the same key, and within either layer a repeated key takes the later
  value. There is no config-file key. The entry is split on its first `=`; the
  **key** is 1–64 ASCII letters, digits, `.`, `_`, or `-`, beginning with a letter
  or digit, and the **value** is 1–256 characters (Unicode code points) with no
  control character. An invalid label is a usage error (exit 2) before any rule is
  judged, naming the entry and whether it came from `--label` or `LLMLINT_LABELS`.
- **In the record:** a labelled run's record carries a top-level `"labels"`
  object (string → string, keys sorted). An unlabelled run's record has no
  `labels` key at all — read its absence as `{}`. `history <id> --format json`
  prints the record as stored. Every entry of the `history --format json` listing
  always carries `"labels"` (`{}` when the run had none), and the human listing and
  single-run view print a labelled run's labels.
- **Filtering:** `history --label KEY=VALUE` (repeatable) keeps only runs whose
  labels contain every given pair with an equal value — newest first, with
  `--limit` applied *after* filtering. `history latest --label …` is the newest
  matching run, and `history <id> --label …` shows that run only if it matches.
  When nothing matches, each is a history error (exit 2) naming the filter.
- **The results pointer:** for `--format human` with history on, an unlabelled
  run prints exactly ``See full results with `llmlint history <ID>` `` on stderr,
  as before; a labelled run appends ` (labels: k1=v1, k2=v2)` in sorted key order.
  **To extract the id**, take the stderr line beginning with
  `See full results with`: the id is the text between
  ``See full results with `llmlint history `` and the next backtick. That rule
  holds whether or not labels follow.

### oneharness passthrough

llmlint lets oneharness discover its own `oneharness.toml` by default. To pass
specific oneharness configs instead, list them in `oneharness.config` in the
llmlint config, in `LLMLINT_ONEHARNESS_CONFIG` (separated like `PATH`: `:` on
Unix, `;` on Windows), or with `--oneharness-config <path>` (repeatable). Each
file is forwarded as its own oneharness `--config`, and oneharness **layers**
them: every later file overrides the earlier ones, field by field. llmlint builds
one list, lowest layer first:

1. `oneharness.config` entries, in the order written. Across plugins and nested
   llmlint configs the lists concatenate — the most distant config or plugin
   first, the nearest last — so a shared config's oneharness defaults sit
   beneath yours. A path configured at more than one level is passed once, at
   the nearest config's position.
2. then `LLMLINT_ONEHARNESS_CONFIG`'s paths, in order;
3. then the `--oneharness-config` flags, in order — the command line is the top
   layer, so it wins.

Passing more than one file needs oneharness ≥ 0.18.0, the release that made
`--config` repeatable; on an older oneharness llmlint refuses the run (exit 2,
naming the version it found and that floor) rather than silently using only the
first file. A single file works on any supported oneharness. `-v` prints the
exact `oneharness run …` command, every `--config` included. Override the binary
with `--oneharness-bin` or `$LLMLINT_ONEHARNESS_BIN`.

### Plugins (shared rule sets)

`plugins` pulls other llmlint configs into this one — their rules and agents are
merged in. For the **top-level settings** (template, files, oneharness,
rationales), **the nearer config to the root wins**: your config's settings take
precedence over a plugin's, a plugin's over its own plugins', and an
earlier-listed plugin over a later sibling. A plugin only *fills in* a setting
the including config left unset, so a shared plugin can ship sensible defaults
without overriding what you set locally. The CLI overrides all of them (see
Commands). Each entry is a config file:

- a **local path** (`./team-rules.yml`), resolved relative to the including file;
- a **URL** — `http(s)://` (fetched over HTTPS) or `file://` (read directly).

Resolution is **transitive**: a pulled-in config's own `plugins` are pulled in
turn, and so on. Diamonds and cycles are de-duplicated (each config loads once),
and the chain is bounded at a depth of 100 to fail fast on a pathological graph.

By default a rule name is **unique** across the whole merged config — declaring
the same name twice is an error. To **adjust** a rule a plugin gave you without
restating it, re-declare it with `override: true` and set only the fields you
want to change; every other field (including the `description`) is inherited from
the plugin's rule:

```yaml
plugins:
  - "https://example.com/org-rules.yml@1"   # ships `no_inline_sql`, 1 judge

rules:
  # Keep the org rule's text, but vote it across 3 judges and scope it tighter.
  - name: no_inline_sql
    override: true
    judges: 3
    files:
      include: ["src/db/**"]
```

The override must be set on the **nearer-root** config, and there must be exactly
one base rule (the same name declared *without* `override`) for it to extend — an
`override` with nothing to override is an error, so a typo'd name can't silently
do nothing. When several configs override the same base, the nearest-root
override wins each field.

A rule's `files.include` and `files.exclude` are inherited **separately**, each
from the nearest override that sets it, else the base rule: an override that sets
only `exclude` keeps the plugin rule's `include` (and replaces its `exclude`), one
that sets only `include` keeps the plugin rule's `exclude`, and one that sets both
replaces both. The same holds for any rule against its config: a rule with no
`include` of its own judges within its config's `include`. Either way, a set or
inherited `include` still cannot bring back a path the config's `files.exclude`
denies.

```yaml
rules:
  # Keep the plugin's include for `no_inline_sql`; just skip the migrations.
  - name: no_inline_sql
    override: true
    files:
      exclude: ["**/migrations/**"]
```

To **disable** a plugin rule entirely, override it with `relevance: false` — it's
then never evaluated (reported not relevant, no judge call) and can't fail the
build:

```yaml
rules:
  # Turn off a rule the plugin ships without editing the plugin.
  - name: no_inline_sql
    override: true
    relevance: false
```

URL fetching is built in (a pure-Rust HTTPS client — no `curl` or other external
tools, no system OpenSSL) and honors the standard `HTTP(S)_PROXY` / `NO_PROXY`
env vars. The bundled config-lint plugin ships inside the binary and resolves
**offline**.

A URL may be **pinned to a version** with an `@` suffix matching the plugin
config's own top-level `version`: `@1` accepts any `1.x`, `@1.2` any `1.2.x`,
`@1.2.3` exactly that. A pin is an assertion (a mismatch is a hard error) and a
*range*: `@1` promises that the author's non-breaking bumps reach you
automatically. An *unpinned* URL is fetched every run and never cached.

**The cache follows the pin's promise.** Each fetched document is cached under
the version **it declares** — not under the pin — so `1.2` and `1.4` are two
entries and neither answers for the other. A pinned URL resolves to the newest
cached version satisfying the pin; once that entry is older than the freshness
window, llmlint revalidates it against the origin (a conditional request, so an
unchanged plugin costs no download) and adopts a newer version satisfying the
same pin with no change to your config. A revalidation that *can't* be made —
offline, a transport failure, a refused request — reuses the cached copy and the
run keeps working: the cache is a speed-up, never a network dependency.

**A download that fails for a moment is tried again.** When there is no cached
copy to use, llmlint makes up to five attempts, waiting 1, 2, 4 and 8 seconds
between them, after a transport failure, a timeout (each request may take 30
seconds in all) or an HTTP 408, 429 or 5xx. If the host sends a `Retry-After`,
that wait replaces the next one. Each wait is one line on stderr. llmlint gives
up, exit 2, after the fifth attempt, or as soon as the next wait would bring the
waiting for that plugin past 30 seconds. Any other failure, such as a 404, a
rejected certificate or a document that is no plugin, fails at once.

The cache lives under `$XDG_CACHE_HOME/llmlint/plugins` (override with
`LLMLINT_CACHE_DIR`). `LLMLINT_PLUGIN_TTL` sets the freshness window in seconds
(default `3600`; `0` revalidates on every run) and `LLMLINT_PLUGIN_REFRESH=1`
forces a refetch that replaces what the cache holds.

Two commands make the cache readable when a plugin's rules aren't what you
expect — the symptom is usually not obvious, e.g. a correct `llmlint: ignore`
naming a rule the *current* plugin declares but a stale copy doesn't:

```console
$ llmlint plugins           # one line per cached entry
plugin cache: /home/you/.cache/llmlint/plugins
  https://example.com/org-rules.yml@1  version 1.2  confirmed 2026-08-01T09:12:44Z  newer: 1.4
  https://example.com/org-rules.yml@1  version 1.4  confirmed 2026-09-03T10:02:11Z

$ llmlint plugins clear     # drop every entry; the next run refetches
llmlint: cleared 2 cached plugin entries from /home/you/.cache/llmlint/plugins
```

**A plugin author must still bump the config's `version:` whenever its rules
change** — that declared version is what identifies a cache entry and what a
consumer's pin ranges over, so an unbumped change is invisible to both.
[`llmlint check-version-bump`](#commands--exit-codes) guards exactly this: run it
in CI to fail a change to a versioned config that didn't also bump its
`version:`.

### Linting your llmlint configs

llmlint ships with a **config-lint** rule set that lints llmlint config files
themselves — that every rule's `description` yields a clear, unambiguous verdict,
its `name` is descriptive (non-placeholder) and matches what the description
checks, a conditional rule uses `relevance` instead of bolting "…or not
applicable" onto the description, a rule scoped to a file type or location
uses `files` globs rather than `relevance`, a `relevance` condition scopes the
rule without deciding its verdict, and a description holds only what decides
that verdict — no fix or suppression instructions, provenance or rationale. It's the [Writing good rules](#writing-good-rules)
guidance, enforced (and each rule is phrased to pass its own checks). Each finding
cites the config file + the offending rule's line (`require_line_attribution`).
There are two ways to use it:

- **As a plugin** — add the bundled URL to your `plugins` (it's on by default in
  `llmlint init`), and its rules run against your config files on every normal
  `llmlint` run, alongside your own rules:

  ```yaml
  plugins:
    - "https://raw.githubusercontent.com/nickderobertis/llmlint/main/assets/config_lint.yml@1"
  ```

  The URL ships **inside the binary** and resolves offline (no network, no
  cache), so it works disconnected and needs no pin bump to stay current.

- **As a subcommand** — `llmlint lint-config` is the `lint` command with that
  plugin included by default, so you don't have to add it to your config. It
  first runs the deterministic ignore-directive (comment) check over the config
  files, then judges each config's rules. Point it at specific files
  (`llmlint lint-config path/to/llmlint.yml` judges just that config — the names
  you pass are intersected with the plugin's config-file globs) or let it
  discover every llmlint config in the tree. Handy in CI as a standalone "is my
  config well-authored?" gate.

### Finding where something is defined

Once configs merge across files and plugins, a rule, agent, or setting in the
effective config can come from any of them. Two commands trace an item back to
the file (or plugin URL) you'd edit to change it.

`llmlint where <path>` answers one lookup and prints **just the source**, so it
composes in scripts. The path mirrors the config structure:

```console
$ llmlint where oneharness.model            # a top-level setting
./shared/team.yml
$ llmlint where agents.security             # an agent
./shared/team.yml
$ llmlint where rules.no_inline_sql         # where a rule is defined
https://example.com/org-rules.yml@1
$ llmlint where rules.no_inline_sql.judges  # the file an override set a field in
./llmlint.yml
$ editor "$(llmlint where rules.no_inline_sql.judges)"
```

Because an `override` resolves **field by field**, a single rule can draw its
`description` from the plugin that defined it and its `judges` from your config —
`where rules.<name>.<field>` points at the file that actually set that field (or
the definition site when no override did). An unknown name lists what's available,
and a setting left at its built-in default says so, both exiting non-zero.

For the whole picture at once, `llmlint config --sources` adds a `sources` block:

```jsonc
{
  "config_files": ["./llmlint.yml", "./shared/team.yml", "https://example.com/org-rules.yml@1"],
  "sources": {
    "settings": { "version": "./llmlint.yml", "oneharness.model": "./shared/team.yml" },
    "agents":   { "security": "./shared/team.yml" },
    "rules": {
      "no_inline_sql": {
        "source": "https://example.com/org-rules.yml@1",  // where the rule is defined
        "fields": { "judges": "./llmlint.yml" }            // a field an override moved
      }
    }
  },
  "config": { /* … the merged config … */ }
}
```

A rule with no cross-file override has no `fields` entry; settings and agents are
each kept whole from the nearest-root config that set them, so they have a single
source.

`--sources` also adds `local_files`: every local file the load read, in load
order. Each is `{"path", "kind"}` — `kind` is `config` or `plugin` — and a config
adds `discovered` (whether llmlint found it by its directory), a plugin
`referenced_by` (the config whose `plugins:` entry named it) and `reference` (that
entry as written). A tool that needs the exact local files a run reads takes them
from here rather than re-implementing discovery.

### Listing the rules that judge some paths

`llmlint rules` answers "which rules will judge these paths?" before anything is
written, so an agent can read the bar its work will meet instead of learning it
at review:

```console
$ llmlint rules --files src/api/handler.rs docs/new-guide.md   # paths need not exist
$ llmlint rules --diff main                                    # what this branch changed
$ llmlint rules --files src/api/handler.rs --format markdown   # a section a task can carry
```

`--files PATH...` takes paths that **need not exist**: each is matched as a path
string, relative to the working directory, exactly as `lint` matches a file named
on its command line — against the top-level `files.include`/`files.exclude` (and
`--exclude GLOB`, repeatable), each rule's own `files`, with nested configs and
plugins resolved as `lint` resolves them (a subtree config loads only when a
named path lies under it). Like `lint`, a named file is not hidden by
`.gitignore`, and a whole-file `ignore-file` directive in a file that exists
drops the rule it names for that file. `--diff [BASE]` takes the changed paths
`lint --diff` would judge against `BASE` (any git revision or `A..B` range;
default: the config's `diff_base`, else `HEAD`) — a deleted path contributes no
rule. `-c/--config` and `--cwd` work as for `lint`. A rule switched off with
`relevance: false` never appears. The command starts no harness, makes no model
call, and needs no oneharness configuration.

It prints only the rules whose scoping matches at least one path, each as a
minimal definition, and each agent that judges a printed rule once, with its
framing (the agent's `prompt_template`, empty when it sets none). `--format json`
is the default when stdout is not a terminal; `--format markdown` (the terminal
default) renders the same set as a section: a `##` heading, one `###` subsection
per agent with its framing, then each of its rules as a `####` heading with its
description and the paths it judges (headings inside a framing or description are
demoted below it). The JSON is declared once as `RulesDocument`
(`src/domain/rule_listing.rs`), whose schema is committed at
`tests/fixtures/rules_document/schema.json`:

```jsonc
{
  "schema_version": 1,
  "paths": ["docs/new-guide.md", "src/api/handler.rs"],  // the paths asked about
  "agents": [{ "name": "security", "framing": "You review as a security engineer." }],
  "rules": [                                               // config order
    {
      "name": "no_inline_sql",
      "description": "Queries go through the repository layer; …",
      "agent": "security",
      "paths": ["src/api/handler.rs"]                      // the paths it judges
    }
  ]
}
```

## Commands & exit codes

- `llmlint [FILES...]` — lint (the default). `--format human|json`, `--agent`,
  `--rule`, `--max-parallel`, `--timeout`, `--cwd`. Naming `FILES` says which
  files *this run* is about, and they are **intersected** with the configured
  globs — the top-level `files.include` and each rule's own `files`, which say
  which files that *rule* is about. A file is judged by a rule only when both
  match it, so `llmlint src/api/handlers.rs` judges exactly that file with
  exactly the rules scoped to it; a rule whose globs match nothing you named is
  reported **skipped** for the run (never failed, never a pass over files it
  didn't see). `--exclude` stays a denylist that wins over both. With no `FILES`,
  every rule lints its full glob set as usual. Target individual rules with
  `--rule NAME` (repeatable) or a whole group with `--agent NAME`; an unknown
  rule/agent name is an exit-2 error that lists the available names. A `FILES`
  entry llmlint can't read as a file — absent, or a directory — is an exit-2
  error too (before any model call), never a quietly smaller run, so `llmlint
  --diff origin/master`, a *ref* mistaken for a path, fails loudly instead of
  judging whichever rules their own globs still matched and reporting a pass. (A
  path that resolves but selects nothing — no `--diff` overlap, say — is still a
  clean exit 0; under `--diff` a path deleted from the work tree is accepted; and
  a configured **glob** that matches nothing is normal, reported as a skipped
  rule rather than an error.) Every
  top-level setting also has a flag that wins over the config:
  `--rationales`/`--no-rationales`, `--model NAME`, `--schema-max-retries N`,
  `--prompt-template PATH`, `--max-prompt-chars N` (see [Batching](#batching)),
  plus `--oneharness-bin`/`--oneharness-config`. Pass
  `--diff [<backend>]` to **review only the changed files**: the target set
  becomes the intersection of the changed files with your configured globs (and
  any explicit `FILES`), and each changed file's diff is added to the judge
  prompt so it focuses on the changed lines. A file with an empty diff vs the
  base is skipped with no model call — an empty intersection is a clean exit 0,
  so `--diff` is self-sufficient for the PR-review case without a caller-side
  changed-file computation. Bare `--diff` uses the `git` backend (compared
  against `HEAD`). Git renames are detected at the default similarity threshold:
  the destination carries `rename from`/`rename to` headers and only edited
  hunks; a pure rename remains a target with no changed lines to review. This
  applies only when **every selected rule that selects the destination also
  selects the old path**, using that rule's directory scope, own or config
  include globs, and config/global/`--exclude` denylists. A move in from an
  unselected path is reviewed whole as a new file; a move out stays unlinted.
  Copies are not detected and are reviewed whole because they add duplicated
  code. Git's `diff.renameLimit` is honoured: if git skips rename detection,
  llmlint warns on stderr that affected files are reviewed whole and names
  `diff.renameLimit` as the setting to raise.
  Add `--diff-base <REF>` to compare against a different git
  revision instead of `HEAD` — a branch, tag, commit, or `A..B`/`A...B` range —
  so `--diff --diff-base main` reviews exactly what the current branch changed
  versus `main` (the PR-review case). A **plain ref uses three-dot / merge-base
  semantics** — the same as a PR's "Files changed": the diff is taken from where
  the branch diverged (`merge-base(REF, HEAD)`), *not* the base tip, so commits
  that landed on the base branch **after** your branch forked aren't reported as
  your branch's changes (no false positives from a stale, behind-the-base
  branch). Pass an explicit **`A..B` range** when you want git's raw two-dot
  behavior instead — it's forwarded untouched. The base can also be set once in
  config as `diff_base:` (the flag overrides it). Pass `--plan-only` to print how the run
  would batch (agents, batches, files excluded as ignored, rules left unjudged) and
  exit — no model call, no history write.
- `llmlint check-ignores [FILES...]` — validate the *structure* of inline
  `llmlint: ignore` directives in the target files, **deterministically and with
  no model call** (`-c/--config`, `--cwd`; pass `FILES` to scope it, e.g. the
  changed files in a pre-commit hook). This is the same pre-flight `lint` runs,
  split out for the fast static-check loop: exit `0` when every directive is
  well-formed, exit `2` (located `file:line:`) on a typo'd / reason-less /
  unbalanced one.
- `llmlint check-version-bump [FILES...]` — verify that every **versioned config**
  (one declaring a top-level `version:`, i.e. a published [plugin](#plugins-shared-rule-sets)
  consumers pin with `@`) that changed vs a base **also bumped its `version:`** —
  **deterministically and with no model call**. Otherwise a consumer pinning `@1`
  silently picks up new behavior under an unchanged version. It checks the
  discovered llmlint config files, or the exact `FILES` you name (the way to guard
  an oddly-named plugin config no standard glob matches). Compares against `HEAD`
  unless you pass `--diff-base <REF>` (a branch/tag/commit/range, e.g.
  `--diff-base main` to check what your branch changed) and `--diff <backend>`
  (default `git`). A config with no `version:` is a clean no-op that never touches
  git; exit `0` when every versioned config that changed was bumped, exit `2`
  listing any that weren't. A rename without hunks has unchanged content and
  needs no bump; a rename with edits must bump its version like any other edit.
- `llmlint validate` — run **every deterministic, model-free check in one pass**:
  config structure, `llmlint: ignore` directives, and version bumps. The fast
  static gate for a project — it chains the standalone checks above through the
  same code, so it never disagrees with running them one by one (`-c/--config`,
  `--cwd`, `--diff-base`). Exit `0` when all pass, `2` on the first failure (which
  names the offending check). The LLM-as-judge passes stay in `lint`/`lint-config`.
- `llmlint lint-config [FILES...]` — lint llmlint config files with the bundled
  [config-lint](#linting-your-llmlint-configs) rules, without adding the plugin to
  your own config. It's the `lint` engine with that plugin forced on: it first
  runs the deterministic comment (ignore-directive) check, then judges each
  config's rules. Shares `lint`'s flags (`--format`, `--model`, `--timeout`,
  `--cwd`, `--diff`, …) and its `FILES` handling, so naming configs narrows the
  run to them (intersected with the plugin's config-file globs, which is what
  leaves an oddly-named file's rules skipped); the config source is fixed, so
  `--config`/`--agent`/`--rule` aren't taken. Same exit codes as `lint`.
- `llmlint init` — write a starter config (`--with-template`, `--global`, `--force`).

  ![llmlint init writing a starter llmlint.yml](docs/screenshots/init.svg)
- `llmlint config` — print the merged config and the ordered list of sources that
  contributed, as JSON. Add `--sources` to also trace every rule, agent, and
  setting back to the file (or plugin URL) it came from — see
  [Finding where something is defined](#finding-where-something-is-defined).

  ![llmlint config printing the merged config and its sources as JSON](docs/screenshots/config.svg)
- `llmlint where <path>` — print the single source of one config item: a setting
  (`oneharness.model`, `version`), `agents.<name>`, `rules.<name>`, or a rule
  field `rules.<name>.<field>`. See
  [Finding where something is defined](#finding-where-something-is-defined).
- `llmlint rules --all` — print every rule the configs in force declare, with its
  text, source and line, as the `rule-set` document or (`--format human`) text.
- `llmlint rules (--files PATH... | --diff [BASE])` — print the rules that would
  judge those paths (which need not exist yet), each with its description and
  judging agent, and each of those agents once with its framing, as JSON or
  (`--format markdown`) a section a task can carry. No harness, no model call. See
  [Listing the rules that judge some paths](#listing-the-rules-that-judge-some-paths).
- `llmlint doctor` — check that oneharness is installed and reachable.

  ![llmlint doctor reporting the resolved oneharness version](docs/screenshots/doctor.svg)
- `llmlint history [ID]` — inspect [logged run results](#results-logging--history).
  With no id, list recent runs; with an id (or `latest`), show that run's full
  results. `--status pass|fail|skipped|not_relevant` and `--rule NAME` (both
  repeatable) drill into part of a run; `--path` prints just the record's file
  path; `--format json` emits the raw record (or a JSON array when listing);
  `--dir`/`--cwd`/`--limit` tune where and how much.
- `llmlint history overview|runs|run|diff|conversation|rules|rule|usage|prune|refresh` —
  [ask about rules and runs](#asking-about-rules-and-runs) across every repository
  recorded, see how much space that takes, remove runs, and ask
  [discovery plugins](#history-from-somewhere-else) for what is new.
- `llmlint fingerprint` — print one stable digest of everything that decides a
  `lint` verdict: exactly one line on stdout, 64 lowercase hex characters (a
  SHA-256) and a newline, exit `0`. It is the cache key for a judged-lint result —
  e.g. the Nx `runtime` input of a cached lint target, run from the workspace
  root — so a verdict is replayed only for the judge that produced it, and from
  any worktree. It takes the `lint` options that select or change the judge, with
  the same meaning and precedence: `-c/--config`, `--oneharness-config`,
  `--oneharness-bin`, `--model`, `--prompt-template`, `--schema-max-retries`,
  `--rationales`/`--no-rationales`, `--max-prompt-chars` and `--cwd`; run with the
  same options and environment as a `lint`, it describes the judge that `lint`
  would run. It makes **no model call** — it only asks oneharness for its version
  and its resolved configuration (`oneharness config`). `--format json` prints
  `{"fingerprint": <digest>, "oneharness_config_files": [...]}` instead, the
  second listing, as absolute paths, every oneharness config file that resolution
  read: the named ones, the discovered `oneharness.toml`, and each `extends`
  parent.

  The digest covers llmlint's own version; the effective merged configuration
  (after `LLMLINT_*` and flag overrides), with every remote plugin as the version
  actually fetched — so a range pin such as `@1` resolving to a newer version
  changes it; the prompt template in force; and the oneharness configuration the
  judge would run under — the files `oneharness.config` and `--oneharness-config`
  name (or oneharness's own discovered configuration), every `extends` parent,
  and the `ONEHARNESS_*` environment overrides oneharness applies — together with
  the version the oneharness binary reports. A changed model anywhere in that
  harness configuration, directly or through an `extends` parent, changes it, and
  so does a changed confidentiality-domain declaration or chain replacement (the
  `domains` and `domain_replacements` entries oneharness 0.35.0 and later report,
  hashed as reported, as is the `answer_settings` entry 0.38.2 and later report).
  An entry a newer oneharness adds to that report, which this llmlint does not
  know, never fails it: it is hashed as reported (or by its value, if it is
  shaped as a `{value, source}` setting), so it changes this digest but not the
  `--judgment` one below.

  `llmlint fingerprint --judgment` prints a second, narrower digest, in the same
  shapes (one line of 64 lowercase hex; with `--format json`, the same
  `{"fingerprint": <digest>, "oneharness_config_files": [...]}`) and taking every
  option above with the same meaning. It is a key for **whether a past verdict
  still stands** — would this judge still decide the same way — where the default
  digest stays the cache key for **replaying** one. It covers what the judge is
  asked and the settings oneharness says can change its answer: the effective
  merged configuration less the keys that only name where the oneharness
  configuration lives (`oneharness.config`, `oneharness.bin` and their
  `LLMLINT_*` and flag equivalents); every remote plugin at the version actually
  fetched; the selected rules; the prompt template in force; the options that
  change a prompt or its split (`--model`, `--rationales`/`--no-rationales`,
  `--max-prompt-chars`, `--schema-max-retries`); and the `answer_settings` object
  `oneharness config --format json` reports for the configuration the judge would
  run under — each candidate the selection reaches, with its `model` and the
  settings that can change an answer (`mode`, `allowed_tools`, `args`,
  `reasoning`, `system`, ...), read with the same files and environment as the
  default digest. It **leaves out** llmlint's own version, the oneharness binary's
  version, the oneharness configuration files' text, paths and `extends` chain,
  `ONEHARNESS_*` overrides except as `answer_settings` reflects them, the
  `domains` and `domain_replacements` entries, and every routing setting — so an
  added `unset_env`, a changed `billing`, a variant the chain never reaches, a
  reordered chain or a moved configuration file leaves it unchanged, while a
  changed rule, template, prompt option, plugin version, or candidate `model` or
  setting changes it. The recording-only settings above are left out too. It needs
  oneharness 0.38.2 or later: against a oneharness whose report carries no
  `answer_settings` it prints nothing on stdout, names that release on stderr, and
  exits `2`.

  It holds **nothing checkout-specific**: paths inside the lint directory are
  hashed relative to it, and the oneharness binary's path,
  `LLMLINT_ONEHARNESS_BIN`'s path, `HOME`, the plugin cache's location and its
  confirmation timestamps contribute nothing — the same judge in two worktrees at
  different absolute paths prints the same digest. **Recording-only settings**,
  which record a run but cannot change its verdict, are left out as well:
  llmlint's `history.enabled`, `history.max_runs`, `history.diffs`, `history.dir` and
  `history.discovery` (with
  `LLMLINT_HISTORY_ENABLED`, `LLMLINT_HISTORY_MAX_RUNS`, `LLMLINT_HISTORY_DIFFS`,
  `LLMLINT_HISTORY_DIR`, `LLMLINT_HISTORY_DISCOVERY` and `LLMLINT_NO_HISTORY`), and oneharness's `history`, `history_dir`,
  `history_pointer_file` and `history_labels` — so an orchestrator's per-attempt
  run labels never turn a replay into a miss. So is every rule's
  [`metadata`](#documenting-a-rule-for-people), which no judge is told.

  On failure — a config that does not parse or validate, a plugin that cannot be
  resolved, a harness configuration that cannot be read or resolved, a oneharness
  that cannot report its version — it prints **nothing on stdout**, names the
  cause and the next step on stderr, and exits `2`.
- `llmlint plugins` — report the [plugin cache](#plugins-shared-rule-sets), one
  line per cached entry, so a plugin resolving to an unexpected version is visible
  rather than inferred; `llmlint plugins clear` empties it so the next run
  refetches. Deterministic: no model, oneharness, or network call. Run
  `llmlint plugins --help` for its flags.
- `llmlint schema [NAME]` — print the JSON Schema (2020-12) of one of the
  documents rules, runs and rule history are written in (`rule-set`,
  `history-run`, `history-rule`, …; `llmlint schema --help` lists them), or with
  no `NAME` one schema whose `properties` map every document's name to its type.
  `llmlint rules --all` and the `llmlint history` questions write them. Each is one
  JSON object with
  `schema_version: 1`, where a fact that was never recorded is `null`. A reader
  should ignore members it does not know: a new optional member keeps the version,
  and any other change raises it. Reads no config and makes no model call.

Exit codes: `0` all rules hold · `1` at least one violation · `2` usage,
configuration, or harness error (could not complete the lint). A run exits `0`
only when **every selected rule has a verdict**: each judge call's reply is held to
the rules that call selected, so a selected rule the reply leaves unanswered is an
errored result naming it ("the judge returned no verdict for it"), and a rule the
reply names that the call did not select is an errored result naming it and is
never counted as passed — with `judges: N`, each of the N calls is held to it.

## Testing your rules

[llmlint-test](llmlint-test/README.md) pins a rule's verdicts to real
history. Register a commit, say what each rule should say about its change
(`result: fail`, `relevant: false`, or what the `rationale` should say), and
`llmlint-test run` judges exactly that change under today's rules. It runs on
a snapshot carrying today's `AGENTS.md` files and configs to where they
belonged at that commit, so a reworded rule that stops catching what it caught
fails a test. It first refuses a commit that a rebase moved, naming the likely
counterpart.

## Development

```console
just bootstrap   # toolchain components + fetch + the pinned bun and Nx (from a clean clone)
just check       # the gate, through Nx, over what the change can reach: fmt, clippy
                 # -D warnings, shell + workflow lint, TypeScript lint + types,
                 # tests + 95% coverage, docs
just check --all # the same gate as a full sweep of every project
just test-e2e    # the e2e binary journeys in isolation
just deps-check  # cargo deny + cargo machete
just lint-live   # opt-in: ad-hoc lint against the REAL oneharness + a real harness
just live-claude # opt-in: live e2e — built llmlint → real oneharness → real harness
```

Tests drive the real `llmlint` binary against a hermetic mock-oneharness fixture.
The live tier (`just live-claude`, and the ad-hoc `just lint-live`) drives the
whole stack end to end against a real, authenticated harness — the only thing that
makes real model calls, and out of the `check` gate. It runs on PRs in its own
workflow across Linux/macOS/Windows, so a missing CLI, auth, or oneharness is a
hard failure, not a skip.

## License

MIT — see [LICENSE](LICENSE).
