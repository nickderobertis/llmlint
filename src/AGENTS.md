# src/AGENTS.md — the llmlint crate

The published crate (lib + bin `llmlint`): its conventions and its architecture.
Its Nx project is rooted here (`src/project.json`) although the package is the
root `Cargo.toml` (see the root AGENTS.md, Stack and composition).

## How llmlint drives oneharness

llmlint shells out to `oneharness run` once per `(agent, judge, batch)` (plus a
bounded corrective re-ask — see the scope bullet below), passing the rendered
template via `--system-file` (a temp file, not an inline argv string — the
briefing carries every changed file's inlined diff, so an inline `--system`
would trip the OS `Argument list too long` limit; `--system-file` needs
oneharness >= 0.3.12), a generated JSON Schema via `--schema` (oneharness
validates it and re-prompts on failure), and `--format json` (oneharness's
default output is a human text view), then reading the per-result `structured`
value. **oneharness is a runtime prerequisite** — found on PATH, overridable via
`--oneharness-bin` / `LLMLINT_ONEHARNESS_BIN` / config, with a **sibling
fallback**: when nothing is overridden and PATH has no `oneharness`, llmlint
probes for one beside its own executable (`Client::new` in `src/io/oneharness.rs`).
That is how tool-isolating installers (`uv tool install`, `pipx`) lay out the
llmlint-cli wheel and its oneharness-cli dependency — one private venv `bin/`
with only llmlint linked onto PATH — so those installs work with zero flags;
PATH always wins over the sibling so an environment's chosen oneharness is never
shadowed. `llmlint doctor` checks resolution and names the resolved path. The
harness reads target files on-demand with its own tools.

- **Read-only mode + system-by-file + minimum version:** llmlint is a judge,
  never an editor, so every `run` passes `--mode read-only` — the harness may
  read target files but can't edit them or run commands (needs oneharness >=
  0.3.0). It also passes the rendered system prompt by file (`--system-file`, so
  a large briefing never trips the OS argv limit — needs oneharness >= 0.3.12).
  A deferred builtin tool is reported as a named `failure_kind: "tool_deferred"`
  since 0.3.21, which is what lets llmlint give the specific deferred-tool
  diagnostic (below) instead of an opaque schema error. The floor is
  **oneharness >= 0.14.0** (`oneharness::MIN_VERSION`): every `run` passes
  `--format json` (beside `--compact`) because oneharness's default output is a
  human text view, and an older binary refuses `--format` as an unknown
  argument. Both `lint` (pre-flight, once per run) and
  `doctor` parse `oneharness --version` and fail with a clear exit-2 error when
  the binary is older (or its version can't be parsed) rather than letting a
  missing flag blow up mid-run. Bump `MIN_VERSION` in `src/io/oneharness.rs` and
  the `oneharness-cli` floor in `pyproject.toml` together when the floor moves; a
  unit test beside `MIN_VERSION` gates them against each other, and the mock
  oneharness reports `MIN_VERSION` as its default version rather than restating it.

- **Deferred-tool diagnostic (convention, issue #142):** the judge *inherently*
  uses tools — it reads the code it judges — so a harness deployment that
  **defers** builtin tools to an external controller instead of executing them
  inline (a bridged/managed Claude Code session, empty
  `tengu_non_deferrable_builtins`) makes every judge call dead-end with no
  verdict. oneharness (since 0.3.21) names this as `failure_kind: "tool_deferred"`
  on the result (status may be `ok`; `structured` null) with an actionable
  `error`. `parse_verdicts` (`src/io/oneharness.rs`) checks that **before** the
  schema/no-structured branches and raises `Error::ToolDeferred`, surfacing
  oneharness's detail inside a pointed message (run from a standalone shell / CI),
  never the generic "failed schema validation / no JSON value could be extracted"
  the issue chased. `llmlint doctor --probe` catches it up front: an opt-in,
  billed probe that asks the harness to read a temp file and confirms the tool
  *executed* (`Client::probe` → `ProbeOutcome`), rather than only that the binary
  answered. The requirement (harness must execute tools inline) is documented in
  the README.

- **Fallback-winner selection (convention):** in oneharness **fallback** mode the
  `results` array lists every *attempted* harness in priority order — so
  `results[0]` may be one skipped as unavailable, not the one that ran. llmlint
  reads the verdict from the harness oneharness names in the top-level
  `fallback.ran` (falling back to the first `results` entry that produced
  structured output), never blindly `results[0]` (`select_winner_index` in
  `src/io/oneharness.rs`). A non-fallback run has one result, so `results[0]` still
  wins. Only when a whole chain left no successful harness does llmlint error, and
  then the message names the entire chain (`fallback_chain_error`) rather than a
  single skipped harness's "no structured output".
- **Verdict polarity (convention):** rules are authored as positive invariants.
  `holds=true` = property holds (pass); `holds=false` = **violation** (fail).
  llmlint exits non-zero when any rule's final verdict is `false`.
- **Relevance (convention):** a rule's `relevance` declares when it should be
  evaluated — `true` (default, always evaluate; the judge may not opt out),
  `false` (never; reported not relevant with no judge call), or a natural-language
  condition the judge decides *before* the verdict. A conditional rule's schema
  inserts a `relevant` boolean before `holds` (gated so `holds` is required only
  when `relevant=true`), so a not-applicable rule is distinguishable from a true
  one instead of every `description` carrying its own "or not applicable" clause.
  A not-relevant outcome is neither pass nor fail — it never fails the build.
- **Line attribution (convention):** a rule's `require_line_attribution: true`
  declares that *every* violation it reports must cite a concrete `file` and
  `line` (off by default, since some findings — e.g. cross-cutting architectural
  drift — genuinely can't be pinned to one source line). Enforcement is layered,
  not a per-violation back-and-forth: the generated schema marks each violation's
  `file`/`line` **required** (so oneharness re-prompts the judge to localize the
  *whole* verdict object in one batched turn), and the default template asks for
  it up front. The deterministic backstop is post-vote in `commands/lint.rs`
  (`domain::attribution::unlocalized_errors`): a *failing* opted-in rule that
  still surfaces a violation without a file+line is one batched exit-2 error
  (listing all of that rule's unlocalized messages), never a silently-imprecise
  pass-through. Wired through `Rule` → `ResolvedRule` → `RuleSpec`/`SchemaRule`
  like `rationale`/`relevance`; inherited/overridable the same way.
- **Per-file scope + wrong-file validation (convention):** a judge call batches
  an agent's rules over the **union** of their files (fewer invocations than one
  call per distinct file set), so different rules apply to different files in the
  same prompt. The rendered template tells the judge, per file, exactly which
  rules apply — listing the apply-set or, when shorter, the skip-set (the
  token-cheaper spelling; see `domain::applicability::per_file`). After the judge
  answers, any violation pinned to a file **outside** that rule's scope (a "wrong
  rule in wrong file") is rejected: llmlint re-asks once (`MAX_REWORKS`) with the
  exact per-file rule lists (`applicability::rework_prompt`). If a wrong-file
  violation survives the rework it is dropped deterministically, and a fail whose
  *entire* basis was out-of-scope flips to a pass — a mislocated finding can never
  redden the build. The cleanup is pure (`applicability::clean_verdict`); the
  matching normalizes paths (`norm`) so a judge's `./src/a.rs` matches `src/a.rs`.
- **Ignore directives (convention):** target files may carry inline
  `llmlint: ignore[rule, ...] <reason>` (line-scoped),
  `llmlint: ignore-file[...] <reason>` (file-scoped), or the block-scoped pair
  `llmlint: ignore-block[...] <reason>` … `llmlint: ignore-end[...]` (the close
  names the same rule(s) and carries no reason) comments. llmlint validates only
  their *structure* deterministically — specific configured rule(s) + a reason
  (except `ignore-end`), plus block pairing (every `ignore-block` closes, every
  `ignore-end` matches an open block, no double-open of a rule; blocks track each
  rule independently, so two opened together may close separately and blocks for
  different rules may overlap), else exit 2. The parser is `src/domain/ignore.rs`;
  the file-resolution + scan wiring is shared in `commands/ignores.rs`
  (`io::files::read_text` per target file) and used by both the `lint` pre-flight
  and the standalone, model-free `check-ignores` command (`commands/check_ignores.rs`),
  so the fast static check and the full run can never disagree about what's valid.
  Keep that one shared path — don't reimplement the scan in a command.
  `lint --no-ignore-check` skips **only** this structural pre-flight (honoring below
  is untouched), for a pipeline that already runs the structural check as its own
  step: our `lint-llm-diff` recipe passes it so the LLM judge can review files that
  legitimately hold *example* directives (docs, the parser, `tests/e2e/main.rs`)
  without the gate tripping, while `lint-llm-validate` still runs the structural
  check with the `ignore-scan-exclude` denylist. The gate is skipped, not weakened —
  `check-ignores`/`validate` remain the enforcing path.
  **Honoring** them is now llmlint's own job, deterministic and layered by scope:
  `ignore::suppressions` parses each well-formed directive into per-rule line spans
  (`ignore-file` → whole file; `ignore` → its line and the one below;
  `ignore-block`…`ignore-end` → the spanned lines). A **whole-file `ignore-file`**
  is honored *up front in the planner* (`plan::build` via `PlanContext` +
  `Suppressions::is_file_scoped`): the file is dropped from that rule's **effective
  scope** before the judge runs, so the prompt never carries (nor pays tokens for)
  a file whose every verdict for that rule would be discarded anyway. A rule left
  with no effective file is reported **ignored** (`Outcome::Ignored`, a reasoned
  exemption distinct from an incidental `Skipped`), never judged; a file every
  declaring rule ignores leaves the batch union entirely (surfaced as an *excluded*
  file in the plan explanation). Line/block ignores (which leave judgeable lines)
  stay a *post-vote* drop in `clean_verdict` (flipping a fail to a pass when that
  removes its only basis) — the backstop that also catches any file-scoped
  violation the judge reports despite the exclusion. The default template still
  documents the line/block forms as a backstop (so the judge's verdict reads true)
  but no longer needs the file-scoped guidance — and a custom `prompt_template` can
  drop the ignore guidance entirely without changing behavior, since llmlint
  enforces it.
- **Token-weighted batching + counterfactual (convention):** within the fixed
  batch count `ceil(n / batch_size)`, `plan::build` assigns rules to batches to
  minimize a **lexicographic, token-weighted objective** (`src/domain/cost.rs`):
  (1) tokens *billed* — Σ over batches of the batch's file-token union (each file's
  content is re-billed in every batch it lands in); (2) per-rule *exposure* —
  Σ over rules of their batch's union (each rule is judged against its whole batch's
  files, so a big union shared by many rules is read many times); (3) a balanced-size
  tiebreak. **At a fixed batch count these never trade off** — you can't split a rule
  into its own call to shrink its prompt — so minimizing per-rule exposure is a free
  quality win over the billing-optimal-but-tied layouts (e.g. it parks a wide-scope
  rule in the *smaller* batch so fewer rules read its heavy files). `cost::Model::assign`
  is a **provable minimum** via branch-and-bound within a node budget, falling back to
  a deterministic greedy + local-search heuristic past it; the exhaustive
  `domain::cost` test suite brute-forces the optimum across a broad shape table and
  asserts `assign` achieves it. File weights are estimated tokens (≈ file bytes / 4,
  computed in `commands/lint.rs` from the text it already reads for ignore-scanning;
  a weightless context falls back to unit file counts, which the pure planner tests
  use). The order-based layout is costed too, only to report the `Optimization`
  counterfactual (billed + per-rule saved) in the explanation.
- **Prompt-size bound (convention, issue #156):** `max_prompt_chars` (default
  `DEFAULT_MAX_PROMPT_CHARS`, under codex's turn limit) caps system + user prompt
  characters per judge call. `domain::promptsize::bound` runs after `plan::build`,
  measuring each run with the same `render_system` the call sends, so the split is
  decided against the real prompt: an over-bound run splits by its sorted files
  into the longest fitting parts (doubling then bisecting), each rule narrowed to
  its files in the part, so every rule still sees each file once per judge index.
  A split rule's parts are **one judge's vote** (`RuleVerdict::merge_parts`, keyed
  by judge index in `lint.rs`), never extra votes. A file over the bound alone is
  judged in parts of its diff (`domain::diffsplit`) or, without `--diff`, of its
  content (`domain::linesplit` — the judge would read it whole, so its content
  counts; `lint.rs` appends each part's section to any template's output, so a
  custom template cannot drop it); a file that fits keeps its prompt unchanged.
  Each part is sized under its own number and the settled part count
  (`promptsize::settle`), so it is the longest that truly fits. Only a file whose single
  diff or content line cannot fit beside the overhead is never sent — one
  errored result per agent and file. The parts are a pure function of the input
  file, rules, template and bound, so anything new that can change a split must
  reach `llmlint fingerprint`'s material too. The rework prompt is
  held to the bound too (skipped, falling back to deterministic cleanup).
- **A reply answers exactly its batch (convention):** `applicability::
  hold_reply_to_batch` compares each reply's rule names to the call's rules: an
  unselected name is dropped and an errored result, an unanswered selected rule is
  an errored result. So exit 0 means every selected rule has a verdict.
- **Plan explanation + `--plan-only` (convention):** `plan::build` returns, beside
  the runs, a `PlanExplanation` built *while deciding* (so it can never drift): per
  agent → judge index → batch, the batched rule set, the effective file union, the
  files reused across the batch's rules (the grouping's justification), any files
  excluded because every declaring rule `ignore-file`s them, plus the rules left
  unjudged with their reason and the batching counterfactual. It also states the
  **actual lint set** up front: `linted_files` (the distinct union across every
  batch — computed while planning, so it can't drift) drives the header's
  "linting N file(s)", making clear what gets judged without counting across
  batches. Under `--diff` the header also names `diff_excluded_files` — files that
  matched the globs but were dropped as unchanged/deleted vs the base (set by the
  `lint` command after building, since the planner is diff-unaware) — so a smaller
  lint set is explained, not a mystery. It renders as a
  readable tree (`to_human`) and serializes (`Serialize`). At `-v` the `lint`
  command **narrates it up front — before the judges run** (to stdout, then the
  results follow), so a reader sees what will be linted and how it batches, then
  watches it execute, rather than meeting the plan only at the end of the report;
  the human `Report` deliberately does *not* re-render it (no duplication). It is
  still attached to the `Report` (`with_plan`), so `--format json` carries it under
  `plan` and the history record persists it — one source, no drift. `--plan-only`
  prints the explanation and exits before any oneharness call or history write — a
  zero-cost batching-debug view. **Agents are
  the hard isolation boundary:** the planner never batches rules across agents even
  when their harness/model/template are identical and merging would save tokens —
  an agent split is user intent (isolating rules that interfere when judged
  together), asserted in `plan.rs` tests.
- **Explicit `FILES` intersect the globs (convention):** a rule's globs say which
  files the *rule* is about; the positional `FILES` say which files *this run* is
  about; a file must satisfy **both** to be judged (`ignores::resolve_files`, over
  `files::keep_included`). Naming a subset therefore narrows every rule, including
  one with its own `files` — which used to win outright, discarding the passed set
  and pulling its whole glob match back in, so "judge exactly these files" was
  unexpressible and the only way to bound a run was to `--exclude` the complement.
  A rule's *effective* filter is its own `files` when it declares one, else its
  config's (the `RuleScope` fallback), and the intersection applies to both, so a
  passed file no rule is about is judged by none of them rather than by the
  subset that happen to lack a `files` block. An **empty `include`** still means
  every file, so a config with no `files` block judges exactly what was passed
  (the common case, unchanged). An empty intersection leaves the rule with no
  files: it is **skipped for this run** — counted in the summary, named at `-v`,
  listed under "not judged" in the plan — never an error and never a pass over
  files it never saw. `exclude` stays a denylist over the result, winning even
  over an explicitly-named file. With no `FILES` at all, resolution is exactly
  what it was.
- **Explicit `FILES` must be readable (convention):** a positional `FILES` entry
  is a per-invocation assertion that *this file is there to be judged*, so one
  llmlint cannot read as a file is an exit-2 usage error (`check_cli_files` in
  `commands/lint.rs`, over `files::unresolved`) — reported in `read_text`'s own
  `reading <path>: <os error>` wording so `lint` and `check-ignores` read as one
  tool (both raise it through `ignores::reject_unresolved`), and raised before rule
  selection, planning, or any judge call, so a bad invocation costs nothing.
  Silently accepting one narrows what is judged without saying so — under
  intersection semantics a mistyped path simply falls out of every rule's set, so
  nothing downstream would ever try to read it — and the run then reports a
  confident pass over a fraction of the ruleset — the same false green
  `validate_filters` guards for `--rule`/`--agent`. It lives in the shared
  `lint::run_loaded`, so `lint` and `lint-config` get it from one place, and in
  `check_ignores::run` for the standalone scan.
  **Existence is not the bar — readability is:** `unresolved` decides by
  attempting `read_text`'s own read rather than stat-ing, so a *directory*
  (present, yet not a file any judge could read) is rejected like an absent path,
  while a **binary file stays a valid target** (`read_text` decodes it to `None`;
  only the decode, not the read, distinguishes it). Doing the identical read is
  what keeps this from ever disagreeing with the ignore scan moments later.
  Two deliberate non-errors: a path that **resolves but selects nothing** (no
  `--diff` overlap, an `exclude`, a scope it falls outside) is a legitimate empty
  selection, and under `--diff` a tracked file **deleted** from the work tree is
  accepted (it is what a `git diff --name-only` wrapper passes, and
  `restrict_to_changed` already drops it). That exemption is held to *absence*
  (`Unresolved::missing`) — only an absent path can be a deleted file, so the
  backend is asked only about those, and a present-but-unreadable path is never
  waved through even when the backend reports changes for it (git answers a
  directory pathspec with its whole subtree's diff). A **glob** that matches
  nothing is *not* an error either — the decision is that a glob and a passed
  path are different speech acts. A glob is a declarative pattern whose empty
  match is a normal state here (a subtree in the cascade, a `--diff`
  intersection, an `exclude`, a repo-wide config shared across areas), and —
  unlike the `FILES` case — the narrowing is **already reported on three
  surfaces**: the default summary counts the skip with no flag, `-v` names the
  rule with `no files matched`, and the plan explanation lists it under "not
  judged" (so `--format json` and history carry it too). What made the `FILES`
  bug a false green was invisibility, not narrowing, and that is absent here. A
  bare warning is rejected for the same reason the repo has no warnings-only
  mode: it would fire on every legitimate empty match and train readers to
  ignore it. Pinned by
  `a_config_glob_that_matches_nothing_is_reported_not_rejected`.
- **Diff context + changed-file filter (convention):** `--diff [<backend>]`
  **restricts the run to the changed files** and adds each one's diff to the judge
  prompt so it reviews only the changed lines (bare `--diff` defaults to `git`,
  compared against `HEAD`). The default target set becomes the **intersection of
  the changed files with the configured globs** (and any explicit `FILES`): a file
  with an empty diff vs the base is dropped from planning with no model call, a
  deleted path (a diff but no file on disk) is dropped too, and a rule left with no
  files is skipped — so an empty intersection is a clean, model-free exit 0. This
  is `restrict_to_changed` in `commands/lint.rs`, applied right after the diffs are
  computed (once, at the I/O boundary, over every glob-resolved target) and before
  the ignore/suppression scan and planning, so the whole engine downstream sees
  only the changed set. The capability is
  **backend-agnostic**: `src/io/diff.rs` defines a `DiffProvider` trait and a
  `DiffBackend` value enum; `GitDiff` is the first impl (`git diff`, with an
  unborn-HEAD `--cached` fallback) and `provider()` is the only place that maps a
  backend to an impl, so a new VCS/range source is a variant + impl with no
  call-site changes — `lint` only talks to the trait. The kept files' diffs are
  **inlined per file in the prompt's "Target files" section**: each changed file's
  unified diff is shown right under its applicability line (rules + diff together),
  so the judge sees a changed file's scope and change in one place.
  **Ignore-aware trimming (`src/domain/diffmodel.rs`):** before a file's diff goes
  into the prompt, it is parsed into *change runs* (maximal contiguous `+`/`-`
  blocks, bounded by context) keyed by new-file line; a run whose every added line
  is ignored (line/block directives) for *every* rule that still applies to the
  file is replaced with an honest one-line marker, never a line pulled from the
  middle of a run (that would misrepresent its neighbors) and never a pure deletion
  (no new-file line to match). This trims tokens for wholly-ignored changes while
  the post-vote cleanup stays the actual enforcement. The
  same diffs stay available to a custom `prompt_template` as the `diffs` context
  block (and per-file as `file_rules[i].diff`), so a `{% if diffs %}…{% endfor %}`
  block still works. An untracked never-added file has no `git diff` output, so it
  counts as unchanged and is skipped (stage or commit it to review it). A
  `--diff git` run outside a git work tree is a clear exit-2 `Error::Diff`, never
  a silent empty diff. **Hook-proof spawns (convention):** git's
  repository-selection environment variables **outrank `-C`**, and every git hook
  exports `GIT_DIR` for the repository it fired in (`pre-push` adds
  `GIT_INDEX_FILE`) — so an inherited environment would make `--diff` silently
  judge the hook's repository instead of the root it was given, a false clean
  with a green exit code. llmlint's flagship deployment *is* a pre-push hook, so
  every git spawn goes through one helper, `diff::git_command`, which clears them
  (the list is `AMBIENT_REPOSITORY_VARS` in `src/io/diff.rs` — that constant is
  the only place it is written down) and leaves `-C` as the only repository
  selector. Add no bare `Command::new(git_bin)` — including in tests, where a
  scratch repo built with an ambient `GIT_DIR` is not a scratch repo at all.
  **Base selection:** `--diff-base <REF>` (clap `requires`
  `--diff`) sets `GitDiff.base` to any git revision or range — a branch, tag,
  commit, or `A..B`/`A...B` — so `--diff --diff-base main` reviews what the
  current branch changed versus `main`. The default (`base: None`) keeps the
  `HEAD` working-tree diff with the unborn-HEAD `--cached` fallback; an explicit
  base is trusted as-is (a bad ref is git's own exit-2 error, never a silent
  fallback). `provider(backend, base)` threads it from `lint` to the impl. A
  top-level config `diff_base:` sets the default base (a cwd-and-up **session
  setting** — `fold_session_settings`, so a subtree never retunes it; in
  `SETTING_KEYS` + provenance); `apply_cli_overrides` lets `--diff-base` win over
  it, and the effective `config.diff_base` is what reaches `provider`. It only
  tunes the base — `--diff` is still the on switch — so `diff_base` without
  `--diff` is inert.
- **Uniform settings precedence (convention):** every top-level (session) setting
  resolves through one chain — **CLI flag > `LLMLINT_` env var > config file >
  built-in default** — mirroring oneharness's `ONEHARNESS_` env convention. The env
  layer is `io::env::apply_overrides` (`ENV_SETTINGS` is the key↔var table; a test
  pins it against `SETTING_KEYS` so a new setting can't silently miss env support).
  It runs **after** the nearest-wins config merge and **before** `apply_cli_overrides`
  (so CLI still wins), folding each set `LLMLINT_*` var into the merged config and
  recording its provenance as `env:<VAR>` (so `config --sources` / `where` stay
  honest). Env is **process-wide**, not cwd-and-up — it tunes the effective run, not
  one directory's config. A var name is the setting path uppercased, `.`→`_`,
  prefixed `LLMLINT_`; bools are `1/true/yes` vs `0/false/no` (case-insensitive); a
  malformed value is an exit-2 `Error::Env` **located to the variable**, never a
  silent skip (validate at the boundary). Only `version` is config-only. The
  structured `files` setting is reported (and env-overridden) at **sub-field**
  granularity — `files.include` / `files.exclude` are their own `SETTING_KEYS`
  entries (like `oneharness.*` / `history.*`), so `where files.exclude` resolves and
  each has its own `LLMLINT_FILES_*` var (a `PATH`-separated glob list). Their merge
  differs by kind: **include replaces** (highest layer that sets it wins — env >
  config), **exclude accumulates** (config ∪ env ∪ `--exclude`), so a per-run
  exclude never drops a config safety exclude. Positional CLI files are *not* a
  layer of `files.include`: they **intersect** whatever include set wins (and each
  rule's own `files`), per the explicit-`FILES` convention above. The exclude
  denylist wins even over an **explicitly-passed** file — a named file matching any
  exclude is dropped (`files::drop_excluded` in the `resolve_files` CLI-files
  branch), the same
  "an include never resurrects an excluded path" rule (issue #128) the glob path
  follows. A session-level `files` override reaches the per-rule scopes captured at
  load via `ignores::retarget_session_scopes` (cwd-rooted scopes only), so a
  `files.include` env/CLI override actually changes what session rules target, not
  just the reported config. The `--exclude` flag exists
  on `lint`/`lint-config` **and `validate`** (so the static ignore-scan sees the same
  target set). Reached by every command that reads the settings — `lint`/`lint-config`
  (via `run_loaded`), `config`, `where`, `validate`; `history` and `doctor` read the
  relevant env var directly. **Back-compat:** the canonical
  `LLMLINT_HISTORY_ENABLED` supersedes the legacy `LLMLINT_NO_HISTORY=1` off-switch
  (honored in `history::resolve` only when the canonical var is unset);
  `LLMLINT_HISTORY_DIR` and `LLMLINT_ONEHARNESS_BIN` keep working, now folded into
  the same scheme (`max_prompt_chars` is `LLMLINT_MAX_PROMPT_CHARS`). When a new
  session setting lands, add its `LLMLINT_` var here.
- **oneharness configs are layered (convention, issue #210):** every resolved
  oneharness config file is forwarded as its own `--config`, lowest layer first,
  because oneharness layers repeated `--config`s (a later file overrides an
  earlier one per field). The one list is `oneharness.config` — concatenated
  across plugins and nested llmlint configs, most distant first and nearest last,
  an exact duplicate kept at its nearest position (`OneharnessCfg::merge_under`,
  the one exception to first-writer-wins session settings) — then
  `LLMLINT_ONEHARNESS_CONFIG`'s `PATH`-separated paths (appended by the env layer),
  then the `--oneharness-config` flags (`resolve_oneharness_config` in
  `commands/lint.rs`), so the command line is the top layer. More than one file
  needs `oneharness::LAYERED_CONFIG_MIN_VERSION` (repeatable `--config`); below it
  `lint` exits 2 naming the found version and that floor, never falling back to
  the first file. One file keeps the `MIN_VERSION` floor and the argv it always
  had, which is why the `pyproject.toml` floor stays at `MIN_VERSION`. The hermetic
  e2e journeys pin the argv; `just test-oneharness` proves the released oneharness
  resolves those layers as intended.

## Architecture

- **`src/domain/` is pure** — config model + validation, template render, schema
  generation, judge/batch planning, per-file applicability + wrong-file/ignore
  cleanup (`applicability`), vote aggregation, violation model, output formatting,
  exit-code mapping. No process/filesystem/env I/O.
- **`src/io/`** owns all I/O: config discovery + merge + `plugins` resolution
  (local files and remote/versioned URLs, fetched over HTTPS with `ureq`/rustls
  and cached on disk — see `src/io/plugins.rs`), file globbing, the oneharness
  subprocess client, embedded assets. Never hide I/O in a helper that looks pure.
  Discovery is **nested** in both directions (`configfs::load_discovered`).
  **Up:** `discover_all` walks from `cwd` to the filesystem root, merging *every*
  config found (one per directory), nearest first — the most-local config is the
  include root and wins, each more distant config (and its `plugins`) filling only
  what nearer ones leave unset (same nearest-root-wins precedence as `plugins`),
  so user/project configs layer for free. **Down (cascade):** `discover_subtree`
  walks into `cwd`'s subtree, and each rule is scoped to **its own config's
  directory** (`Loaded::scopes` → `files::resolve_scoped`), so a subtree config's
  `files` globs root at that directory (`frontend/`'s `*.txt` → `frontend`'s
  files) while resolved paths stay relative to `cwd`. An **empty `files.include`**
  (no `files` block, at any config in the chain) means **every file under that
  config's resolving root** — the repo-wide default in `files::resolve_scoped`, so
  a config with rules but no `files` lints the whole tree from `cwd` rather than
  nothing; `exclude` and the gitignore-aware walk still narrow it. Session settings
  (model/timeout/template/rationales/default `files`) come from `cwd`-and-up only —
  a leaf scopes *rules*, never the whole run; its agents/rules are still
  contributed. Provenance (`Loaded::provenance`) tracks each item's source the
  same way: a subtree rule traces to its own file, and a descendant's settings
  never appear as a session setting's source (they don't take effect). Rule names
  share one namespace (override spans the chain; a real duplicate is an error).
  Agents share one namespace too, but a **subtree agent may only be used by rules
  under its own directory**: a rule whose config sits *outside* the agent's
  directory picking up that agent (its harness/model/prompt) would let a nested
  folder silently retune how an outside rule is judged, so `load_discovered`
  rejects it with an exit-2 error (`agent_origin` tracks each winning agent's
  defining dir + descendant flag). This closes the same descendant-vs-session leak
  for agents that the settings gate closes for scalars. (There is **no
  `agent.files`** — an agent scopes reviewer context/harness/model, not files;
  per-rule `files` is the one file-scoping knob.)
  The cascade is **relevance-gated by the linted files** (`load_with_targets`):
  with explicit `FILES` on the command line, a subtree config is loaded only when a
  passed file lives under its directory — so linting one area never loads (nor
  fetches the plugins of, nor trips a name clash in) an unrelated subtree, and a
  rule's CLI targets are bounded to its own directory (a passed file outside a
  subtree rule's scope is not judged by it; with none under it the rule is
  skipped). No explicit files keeps the full cascade (each subtree config decides
  what its own area lints). The "is the project configured?" check still uses the
  full discovered set, so a project whose only config sits in an unrelated subtree
  is a clean zero-rule run, not a `ConfigNotFound`. `--config` replaces the whole
  walk with no cascade (`load_explicit`, globs rooted at `cwd`).
- **Plugin cache keyed by the resolved version (convention):** a pin (`@1`) is a
  *range*, so it must never be the cache key — keying by it freezes a host on the
  first version it ever fetched, silently and undiagnosably. An entry is
  `<url-hash>/v<version>.yml`, keyed by the version the fetched **document
  declares**, with its metadata beside it in `v<version>.json` — `CacheMeta` is
  that shape, `CACHE_SCHEMA` versions it, and the committed golden
  (`tests/fixtures/plugin_cache/`) pins the persisted form byte for byte — change
  the shape and all three move in the same commit, rather than restating the
  fields here. Resolution takes the newest
  entry satisfying the pin, admits it only while its document still declares the
  version its metadata claims, and revalidates once it is older than
  `LLMLINT_PLUGIN_TTL` (seconds, default 3600; it and `LLMLINT_PLUGIN_REFRESH`
  read the same grammar every other `LLMLINT_*` setting does, and reject the rest). A revalidation that cannot be made
  reuses the entry and never fails the run: a cache is a speed-up, not a network
  dependency. A previous-layout file (named for a *pin*, no metadata) is
  invisible. Keep the diagnosis path working — `llmlint plugins` / `plugins clear`
  and the resolved versions named in the unknown-rule ignore error.
- **`llmlint fingerprint` (contract):** five repositories name it, with no
  arguments, as the Nx `runtime` input of their cached judged-lint target, so its
  output (one line, 64 lowercase hex, exit 0; nothing on stdout on failure) and
  what it covers are a contract — the CLI help and README state it, the e2e
  journeys in `tests/e2e/fingerprint.rs` pin it, and `fingerprint-version`
  (`tests/fingerprint-version/`) proves llmlint's own version is in it. It resolves
  through `lint`'s own code (`load_with_targets`, `env::apply_overrides`,
  `apply_cli_overrides`, `resolve_oneharness_config`) and asks **oneharness**
  for its resolved configuration (`oneharness config --cwd … [--config …]
  --format json`, `Client::resolved_config`) — never re-implement oneharness's
  discovery/`extends`/env resolution here. The hashed material drops every
  `source`, the binary's path and `fingerprint::RECORDING_ONLY` (manager ruling:
  history settings of both tools only record a run), hashes **effective values**
  (defaults explicit; plugins as merged rules plus resolved versions; oneharness
  layers as the one ordered list `lint` forwards), so the same judge spelled two
  ways is one digest, and rewrites the lint directory to `.` and `HOME` to `~` at
  path boundaries. Anything new that can
  change a verdict must reach this material, or a cache replays a stale verdict.
- **`src/commands/`** wires domain + io for `lint` (default), `check-ignores`,
  `check-version-bump`, `validate`, `lint-config`, `init`, `config` (`--sources`
  adds per-item provenance), `where` (locate one config item's source), `rules`
  (the rules that would judge some paths, through `lint`'s own selection;
  its JSON is `domain::rule_listing::RulesDocument`), `doctor`,
  `history` (inspect logged run results), `plugins` (report / clear the plugin
  cache), `fingerprint` (the judge's cache key). `commands/ignores.rs` holds the ignore-directive resolution + scan
  shared by `lint`, `check-ignores`, and `lint-config`.
- **Deterministic (model-free) checks + `validate`:** llmlint's static checks —
  config structure (`domain::config::validate`, at load), inline `llmlint: ignore`
  directive structure (`check-ignores`), and **version bumps**
  (`check-version-bump`) — each have a standalone command that spends **no** model
  or oneharness call, and **`llmlint validate`** (`commands/validate.rs`) runs all
  three in one pass — the fast static gate that sits next to fmt/clippy.
  `validate` routes each step through the *same* shared function the standalone
  command uses, so it can never disagree with running them one by one.
  **`check-version-bump`** (`commands/version_bump.rs` + the pure
  `domain::versionbump`) enforces that a **versioned config** (one declaring a
  top-level `version:`, i.e. a published plugin consumers pin with `@`) that
  changed vs a base **also bumped its `version:`** — otherwise a consumer silently
  gets new behavior under a fixed pin. It decides from a file's own text (does it
  declare a version?) and its unified diff (was the top-level `version:` line
  changed to a different value, or newly added?) alone, reusing the same
  backend-agnostic `io::diff` provider `lint --diff` uses (default base `HEAD`;
  `--diff-base <REF>` for a branch/tag/commit/range). Its target set is the
  discovered llmlint config files, **or** the explicit `FILES` named on the command
  line — the escape hatch for an oddly-named plugin config no standard glob matches
  (e.g. this repo's own `assets/config_lint.yml`; guard it with `just
  check-version-bump`, which diffs it against the PR base). A project with no
  versioned config never needs a git work tree; a versioned config with no repo is
  a clear exit-2 `Diff` error, never a silent pass.
- **Results logging** is a session setting (`history:` — `enabled`/`max_runs`/`dir`,
  default on / last 100 / platform **data** dir). `lint::run_loaded` writes each
  completed run's full results (the pure `Report` JSON plus run metadata) as one
  time-sortable-id JSON record via `io::history`, best-effort (a write failure is a
  stderr warning, never a change to the exit code); only for the human report is the
  id hinted on stderr (stdout stays the clean report/JSON channel). Env overrides:
  `LLMLINT_HISTORY_DIR` (dir, wins over config), `LLMLINT_NO_HISTORY` /
  `--no-history` (off). `llmlint history` reads records back (list / show-by-id /
  `latest`, `--status`/`--rule` filters, `--path`, `--format json`); the store,
  id/clock generation, and record shape live in `io::history` (pure logic
  unit-tested there). Like the other session settings it comes from `cwd`-and-up
  only, in `SETTING_KEYS` + provenance. **Run labels** are not a setting (no
  config key, so absent from `SETTING_KEYS`/`ENV_SETTINGS`): their grammar lives
  only in `domain::labels`, and their user-facing contract is the README's
  "Labelling runs" section, which callers (onejudge) parse against — so change it
  deliberately, never as a side effect. The persisted record is pinned by the
  goldens in `tests/fixtures/history_record/` (its README says why `labels` is an
  optional additive field, and why `RECORD_SCHEMA_VERSION` 2 is stamped only on a
  record holding a split diff's `diff_part`); change the shape, bump the version
  and move the goldens in the same commit. The e2e harness points
  `LLMLINT_HISTORY_DIR` at a per-project temp dir so runs never touch the real data
  dir.
