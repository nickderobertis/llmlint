# tests/e2e/AGENTS.md

<!-- llmlint: ignore-file[agents_md_durable_and_terse] this journey list is the suite's source of truth for what is covered (a feature is not done until its journey lands here), so it is kept complete — every behaviour and its failure path — rather than terse -->

The e2e suite (`tests/e2e/`) is the source of truth for what llmlint does. It
drives the **real `llmlint` binary** (via `assert_cmd`) against the deterministic
`llmlint-mock-oneharness` fixture (passed with `--oneharness-bin`), which stands
in for the one genuinely-external boundary. **Never mock llmlint's own logic**
(config load/merge/include, file globbing, template render, batching, voting,
reporting). Add a journey here when a user-facing behavior lands. The fixture's
own controls (the `LLMLINT_MOCK_*` variables) are in
`tests/mock-oneharness/AGENTS.md`.


Plugin-fetch journeys also set `LLMLINT_CACHE_DIR=<dir>` (an isolated cache),
and the `http://` journeys drive the real built-in HTTPS client (`ureq`)
against a localhost server (with the proxy env cleared). The version/cache
logic is also covered hermetically via `file://` plugins.

## Environment isolation (a test states its whole environment)

Every llmlint command is built through `Project::bare` / `Project::bare_external`
(the one wiring point), which **clears every ambient `LLMLINT_*` and `ONEHARNESS_*`
variable** before the test sets the ones it means to exercise. Build commands that
way — never a bare `Command::cargo_bin("llmlint")`.

The suite runs the real binary as a child process, so it otherwise inherits the
developer's or runner's shell, and llmlint reads env *ahead of* most other layers:
an exported `LLMLINT_ONEHARNESS_BIN` outranks both PATH and the sibling fallback,
so the resolution journeys would silently assert against a binary they never laid
out (this really happened — the tests passed locally and failed on a host that
exports it). The rest of `io::env::ENV_SETTINGS` is the same hazard
(`LLMLINT_FILES_EXCLUDE` shrinks a lint set, `LLMLINT_DIFF_BASE` moves a `--diff`
base), as are `ONEHARNESS_HISTORY_LABELS` and the mock's own `LLMLINT_MOCK_*`.
The sweep is by **prefix**, not a list of variables, so a new setting is covered
the day it lands. `an_ambient_oneharness_override_never_reaches_a_test_command`
pins it: it exports a bogus override and proves a command built here still
resolves the oneharness the test put on PATH.

## Journeys covered

- **Judging code written under other rules** (`reading_other_rules.rs`; the
  outputs llmlint-test reads from this binary, so their shape is a contract):
  under `--unknown-rule-ignores warn` an ignore naming an undeclared rule
  suppresses nothing, fails nothing, and is listed in the JSON report's top-level
  `warnings` array with its path, line and rule (and on stderr for the human
  report); the default, and `error`, still refuse it with exit 2 and no judge
  call; a clean report carries an empty array; the environment and config layers
  set it, the flag winning. `config --sources` lists `local_files` (discovered
  configs, and local plugins with the config and entry naming them);
  `fingerprint --format json` adds the oneharness config files beside the same
  digest.
- **A template's booleans and nones reach the judge in lowercase** (`prompt_words.rs`):
  alone, inside a list and a map, and through `string`, `join` and `tojson`; the built-in
  template still tells each rule, its files and its scope; and a value `join` cannot take
  exits 2 with no judge call.
- All rules hold -> exit 0 (default output is just the `N rules: …` summary);
  a violation -> exit 1.
- A failing rule reports **every** violation the judge returned, across files —
  not the first one found — and a location that breaks more than one rule is
  reported under each. That is the user-visible payoff of the completeness and
  rule-independence instructions in the shipped prompt (whose wording is pinned
  in `domain::template` and, end to end, by `init --with-template` below).
- Output by default lists failing rules with `file:line: message` plus the
  summary; passed/skipped rules are only counted. `-v` additionally itemizes
  every passed/skipped rule on stdout and prints the oneharness debug view
  (exact command + raw result per judge) to stderr — including when a judge
  errors, so a bad run can be debugged. Verbosity never changes the exit code,
  surfaces operational (exit-2) errors at every level, and leaves `--format
  json` untouched (the debug view stays on stderr; stdout stays pure JSON).
- The live-progress view is audience-aware and never corrupts captured output:
  under a pipe (what `assert_cmd` provides) the report lands on stdout and **no
  progress control bytes** (ESC `\x1b`, bare `\r`) appear on stdout *or* stderr —
  under the default `auto`, an explicit `--progress always` (which still refuses to
  animate a non-terminal), and `--progress never`. Inside an AI agent (env
  `CLAUDECODE`) the output stays plain even with `--progress always` + `--color
  auto`. `--format json` is untouched (pure JSON, clean stderr), and an invalid
  `--progress` value is a clap exit-2 error. The renderer itself — the frames the
  view draws and its **self-erase** on completion — is unit-tested on a
  `vt100`-backed `InMemoryTerm` in `commands::progress` (including the
  real-terminal `animate` steady-tick path); the audience predicate +
  agent/CI/`NO_COLOR` detection are pure unit tests in `cli` / `io::terminal`. A
  real-OS PTY round-trip (incl. Windows ConPTY) is a deferred separate tier, like
  `win-color`, kept out of the fast gate so the suite stays dependency-light.
- Multi-judge majority: a single dissent still passes; a majority dissent fails.
- `plugins` merges rules from another file and from a `file://` URL; a pinned
  `http://` URL is fetched once over HTTPS and reused from cache (not refetched),
  while `LLMLINT_PLUGIN_REFRESH` forces a refetch of the same pin **and replaces
  what the cache holds** (the next cache-only run sees the replacement);
  a version mismatch, the removed `llmlint:` scheme, and the renamed top-level
  `include` key are each clear exit-2 errors; the bundled config-lint plugin (a
  URL resolved offline from the embedded copy) catches a bad rule in a config
  (its findings cite a file+line, since every config-lint rule requires
  attribution).
- **Plugin cache freshness.** A `file://` origin the journey rewrites between
  runs stands in for the remote one (`project_with_pinned_plugin` + `publish`,
  `LLMLINT_PLUGIN_TTL=0`), and the localhost `HttpServer` — offering an `ETag` or
  a `Last-Modified`, and able to refuse — stands in for a conditional one. The
  covered ground: a bump reaching a consumer that changed nothing; a fresh entry
  making no request at all; a `304` and an
  unreachable or refusing origin both leaving the run working from cache, until
  `plugins clear` removes that fallback; the reporting verb's answer and the
  cache directory it cannot read; every entry a reader must pass over
  (previous-layout, tampered, malformed, future-schema, mis-named sidecar,
  illegal validator); a
  rejected `LLMLINT_PLUGIN_TTL`/`_REFRESH`; and an ignore naming a rule nothing
  declares reporting the loaded plugins and their resolved versions. The
  persisted metadata shape has committed goldens (`tests/fixtures/plugin_cache/`)
  asserted byte for byte against the real writer, so a renamed, reordered, or
  no-longer-omitted field fails there rather than on the hosts whose caches it
  would make unreadable.
- **Plugin download retries** (`plugin_retries.rs`, over a localhost server that
  replies from a script and times each request): a 503 twice, a 408, a 429 with
  `Retry-After`, one that is a date, zero or unreadable, a connection closed before or in
  the middle of the answer each end in the report a first-time success gives,
  each wait named on stderr and no shorter than promised. A host that stays down
  is given up on after the whole schedule or at the waiting limit; one asking for
  more than the limit, a 404 and a document that is no plugin are asked for once;
  a stale cached copy is used after one failed request. Only the stays-down
  journey waits a schedule out, and it records `telemetry/plugin-outage.json` for
  the `llmlint-plugin-outage-wait-seconds` budget (`budgets.yaml`): keep every
  other journey's waits to a second or three.
- `lint-config` is the `lint` engine with the bundled config-lint plugin forced on
  (no plugin entry needed in the project config): it catches a bad rule in a
  config, passes a clean one, skips cleanly when nothing matches the config globs,
  and runs the deterministic comment (ignore-directive) check **first** — a
  malformed directive in a config is exit-2 before any judge call, even with the
  mock harness wired in.
- A rule with `override: true` extends a same-named plugin rule, inheriting every
  field it leaves unset (including `description`) and replacing only those it
  sets — asserted via the merged `config` dump, and proven to reach the planner
  by a real run where an override bumps `judges` 1 → 3 and three judges execute.
  An override with `relevance: false` **disables** an inherited plugin rule — it
  is reported not relevant with no harness call, and a rule the plugin would
  otherwise fail no longer reddens the build. A duplicate rule name *without*
  `override`, and an `override` with no base rule to extend, are each clear exit-2
  errors.
- `check-version-bump` (deterministic, model-free) flags a versioned config that
  changed vs a base without bumping its `version:`: an unchanged config passes; a
  content edit that keeps the same version is an exit-2 error naming the file; the
  same edit *with* a version bump passes. Across several versioned configs, only the
  changed-and-unbumped ones are named (the bumped one is not), and when more than one
  is unbumped the error batches them all. A brand-new versioned config added vs the
  base passes (it introduces its version). A config that declares no `version:` — and
  an explicitly-named file that declares none — is a clean no-op that never touches
  git; a versioned config with no git work tree is a clear exit-2 `diff (git)` error.
  An oddly-named plugin config (no standard glob matches it) is guarded by naming it
  explicitly and diffing against a base branch, where the default discovery is a
  no-op for it.
- `validate` chains the deterministic checks (config structure, ignore directives,
  version bumps) in one pass: a clean project passes; a structurally-invalid config,
  a malformed ignore directive, and an un-bumped versioned config each fail the whole
  gate (exit 2), routed through the same code as the standalone commands so they
  can't disagree. It threads `--diff-base` into the version-bump step and accepts an
  explicit `-c <config>` (the no-discovery load path).
- YAML anchors, `<<` merge keys, and `x-` stash keys resolve end to end: an
  aliased anchor reaches the rendered prompt and a merged field reaches oneharness.
- A custom top-level `prompt_template` drives the prompt, and an agent's
  `prompt_template` is appended for its rules (both asserted via the dumped prompt).
- Rules for one agent share a single oneharness call by default — even across
  *distinct file sets*, which merge into one call over the union of their files;
  a per-agent `batch_size` splits them into one call per batch. When a split is
  needed the batches are *balanced*, not packed: 4 rules at `batch_size` 3 run as
  2+2 (the fewest batches that respect the cap, sizes within one), never 3+1.
- Per-file applicability: when an agent's rules cover different files, one merged
  call's prompt lists, per file, exactly which rules apply — the apply-set or, when
  shorter, the skip-set ("only these rules apply: …" vs "all rules apply except:
  …"), proving the token-cheaper spelling is chosen per file; when every rule
  covers a file the skip-list is empty and it reads the bare "all rules apply".
- Wrong-file validation + rework: a judge that reports a violation in a file
  outside the rule's scope is re-asked once with the correct per-file rule lists
  (a second oneharness call), and a corrected verdict exits clean. The rework's
  `--prompt` is asserted (via the dumped arg vector) to name the offending
  `(rule, file)` and restate which rules apply to each file — the re-ask is
  correct, not just a retry. If the wrong-file violation survives the rework it is
  dropped deterministically and the fail flips to a pass (no phantom red), with
  exactly one bounded rework call. A cross-cutting violation with no `file` is
  never mislocated, so the scope filter keeps it (the rule still fails) and no
  rework fires. The per-file applicability and the `--diff` diff coexist in one
  merged prompt — each changed file's diff is inlined under its own applicability
  line.
- `--max-parallel` overlaps judges in a wave (proven via a rendezvous barrier);
  a serial wave fails to rendezvous, the negative control.
- Explicit `FILES` **intersect** the configured globs rather than replacing them:
  a rule judges a named file only when its own globs (or its config's, for a rule
  without `files`) match it too. A glob-scoped rule against a named subset judges
  only the intersection — it can no longer pull its whole glob match back in
  (`a_glob_scoped_rule_judges_only_the_named_subset_it_matches`) — and a passed
  file outside the config globs is not judged
  (`explicit_cli_files_intersect_config_globs`). A rule whose globs match nothing
  in the subset is **skipped for this run**, reported on all three surfaces (the
  summary count, `-v`'s `SKIP <rule> (no files matched)`, and `--plan-only`'s
  "not judged") and never errored or counted as a pass over files it never saw
  (`a_rule_whose_glob_misses_the_named_subset_is_skipped_not_errored`). With no
  `FILES`, every rule resolves its globs exactly as before
  (`without_positional_files_a_glob_scoped_rule_still_judges_its_whole_glob`).
  `--exclude` stays a denylist over the intersection
  (`exclude_drops_an_explicitly_passed_file`).
- An explicit `FILES` entry llmlint **cannot read as a file** is a usage error
  (exit 2, naming the path in `check-ignores`' own `reading <path>: …` wording),
  never a silently smaller run — the mistake being guarded is `llmlint lint
  --diff origin/master`, which used to accept a *ref* as a path, judge only the
  rules whose own globs still matched, and exit 0. Covered for an **absent** path
  in plain mode
  (`explicit_cli_file_that_does_not_resolve_is_rejected_before_any_judge_call`),
  under `--diff` bare and with `--diff-base`
  (`diff_explicit_cli_file_that_does_not_resolve_is_rejected_before_any_judge_call`),
  and for `lint-config` (`lint_config_rejects_an_explicit_file_that_does_not_resolve`);
  and for a **directory** — present but unreadable — with and without `--diff`
  (`explicit_cli_directory_is_rejected_like_any_unreadable_path`,
  `diff_explicit_cli_directory_is_rejected_even_though_it_has_changes`, the latter
  pinning that the `--diff` deleted-file exemption is held to *absence*: git
  reports a whole subtree's diff for a directory pathspec, so keying it on "the
  backend saw changes" alone would wave it through). Each asserts an empty
  `LLMLINT_MOCK_SPAWNLOG`, so a bad invocation costs no *process spawn*, let alone
  a model call; the plain-mode test runs a resolving invocation first as the
  positive control, so an empty log means "never executed", not "never wired".
  `check-ignores` and `lint` emit the **identical**
  diagnostic for the same input (`check_ignores_rejects_an_unresolvable_file_the_same_way_lint_does`).
  Only *unusable* is an error: a path that resolves but selects nothing stays
  a clean empty selection
  (`diff_explicit_cli_file_with_no_overlap_is_still_a_clean_empty_selection`), a
  tracked path deleted from the work tree is still accepted under `--diff`
  (`diff_drops_a_deleted_path_without_erroring`), and a resolving path is judged
  exactly as before
  (`explicit_cli_files_that_resolve_are_unaffected_by_the_resolvability_check`).
  A **glob** that matches nothing is deliberately *not* an error and gets no
  warning either; the decision is pinned by
  `a_config_glob_that_matches_nothing_is_reported_not_rejected`, which asserts
  exit 0 *and* that the narrowing is reported on all three surfaces — the default
  summary's skip count, `-v`'s `SKIP <rule> (no files matched)`, and
  `--plan-only`'s "not judged" list.
- include/exclude globbing selects the right files; explicit CLI files override
  the config globs; per-rule `files` override the global globs. A config with
  rules but **no `files` block** lints every file in the tree from `cwd` (the
  repo-wide default), not zero — and that default is still narrowed by `exclude`
  and the gitignore-aware walk (proven in a real git repo). At a cascade scope, a
  subtree config with no `files` block lints its whole subtree, still bounded to
  its own directory. `agent.files` was **removed** — a config that still sets it
  is a clear exit-2 error (it duplicated per-rule `files`).
- The top-level `files.exclude` is a **hard denylist**: a per-rule `files.include`
  narrows within the allowed set and can never resurrect an excluded path (issue
  #128). Proven across every mode a `**/tests/**`-scoped rule could re-include a
  top-level-excluded `tests/fixtures/**` file: the full lint path (excluded file
  never in the prompt), `--plan-only` (never in the plan), `--diff` (a *changed*
  excluded file still never reaches the judge), the cascade (a subtree rule's
  include can't resurrect an ancestor config's excluded path), and the shared
  ignore-scan path (a malformed directive in an excluded-but-rule-included file
  fails neither `lint` nor `check-ignores`, proving the two agree on the target set).
- A rule's own `files` narrows what it inherits **field by field** (issue #291,
  `rule_file_filters.rs`): a rule setting only `exclude` judges only within its
  config's `include` — a root config, a nested folder config whose include names a
  subdirectory, and a config with no include (every file its exclusions leave) —
  and over a local plugin rule, an exclude-only `override` keeps the plugin's
  include (its exclude replacing the plugin's), an include-only one keeps the
  plugin's exclude, and one setting both judges exactly its pair; across two
  override layers each half comes from the nearest that sets it, and an empty
  `files: {}` override keeps what the rule inherits. A set or
  inherited include never brings back a top-level-excluded path. Each journey
  reads the files `lint --rule` sent the harness, discovered and named on the
  command line, and holds `llmlint rules --files` to the same set.
- Agent-namespace footgun guard: a subtree config's agent used by a rule **outside**
  that subtree is a hard exit-2 error (naming the rule, agent, and subtree config),
  so a nested folder can't silently retune how an outside rule is judged; the
  legitimate case — a subtree rule using an agent from its own subtree — still runs.
- `--diff` **restricts the run to the changed files** and adds each one's diff to
  the judge prompt so it reviews only the changed lines, exercised end to end
  against **real git repos**. Bare `--diff` and the explicit `--diff git` both
  inline each changed file's unified diff (a fenced `diff` block carrying its
  `+`/`-` lines) right under that file's applicability line in the "Target files"
  section (additions and deletions across multiple files); diffs use
  `git diff HEAD` so **both staged and unstaged** edits show. The target set is the
  intersection of the changed files with the globs (and explicit `FILES`): an
  unchanged file is dropped entirely — not a target, no model call — so a file that
  changes is judged while its unchanged sibling is not
  (`diff_flag_adds_changed_lines_to_the_prompt`), and a run whose files are all
  unchanged (a clean work tree, or an untracked never-added file that `git diff`
  doesn't see) skips every rule with **no harness invocation at all** (asserted by
  the mock's prompt-dump file never being written —
  `diff_clean_worktree_lints_nothing`,
  `diff_untracked_new_file_has_no_diff_so_it_is_skipped`). Explicit `FILES` are
  intersected the same way (`diff_intersects_explicit_files_with_the_changed_set`),
  and a deleted path passed explicitly (a diff but no file on disk) is dropped
  rather than erroring (`diff_drops_a_deleted_path_without_erroring`). The
  narrowing is **per rule, not all-or-nothing**: with two rules each scoped to
  their own file and only one changed, the changed rule is judged while the other
  is skipped in the same run (`diff_narrowing_is_per_rule_not_all_or_nothing`).
  A run from **inside a git hook** still reads the repository it was pointed at,
  not the one the hook fired in: with `GIT_DIR`/`GIT_INDEX_FILE` exported on the
  child exactly as git exports them to `pre-push` — and pointed at a *different*
  real repo that already has the project's edited content committed — the change
  is still linted and judged (`linting 1 file(s)` + `PASS`), where inheriting
  them reports the false clean in the output a user sees — `linting 0 file(s)`
  and a skipped rule
  (`diff_from_inside_a_git_hook_reads_the_repository_it_was_given`). Both git
  spawn paths are covered: the default `HEAD` base, and the **`--diff-base` ref**
  whose merge base is resolved by its own spawn — there the project's change is
  *committed on a feature branch* (a clean work tree vs `HEAD`), so only a base
  resolved in the right repository surfaces it
  (`diff_base_from_inside_a_git_hook_resolves_the_ref_in_the_repository_it_was_given`).
  The suite's own git scaffolding goes through the same `io::diff::git_command`
  helper, so a scratch repo can't be built against an ambient `GIT_DIR` either.
  Without `--diff` no diff renders even in a git repo with pending changes. Diffs are
  **scoped to
  each judge run's files** — a rule scoped to `src/a.rs` sees only `a.rs`'s diff,
  never a sibling rule's `b.rs`. `--cwd` is the git root (the work tree can live
  in a subdir the process cwd is not). The backend is selected behind a
  `DiffProvider` trait (git is the first impl): an unknown `--diff <backend>` is a
  clap usage error (exit 2) listing valid values, and `--diff git` outside a git
  work tree is a clear exit-2 `diff (git): …` error (never a silent "nothing
  changed"). An unborn HEAD (no commit) falls back to a `--cached` diff instead
  of fataling. `restrict_to_changed` (the changed-file narrowing) is unit-tested in
  `commands::lint`; backend internals (only-changed-files, the `--cached` fallback,
  the non-repo/bare-repo/missing-git errors, `provider` dispatch) are also
  unit-tested in `io::diff`.
- `--diff-base <REF>` compares against a chosen git revision instead of `HEAD`:
  with a baseline on `main` and a committed change on a feature branch (a clean
  worktree vs HEAD), `--diff --diff-base main` renders the branch's change in the
  `## Changed lines` section, while plain `--diff` (default HEAD) sees nothing
  changed and skips every rule with no harness call — proving the change surfaces
  *because* of the base, not by accident.
  `--diff-base` without `--diff` is a clap usage error (exit 2 naming `--diff`),
  and an unknown ref is a clear exit-2 `diff (git): …` error. A **plain ref uses
  three-dot / merge-base semantics** (like a PR's "Files changed"): the diff is
  taken from where the branch forked, not the base tip, so base-branch drift after
  the fork is never rendered as this branch's change
  (`diff_base_plain_ref_ignores_stale_base_branch_drift`, the issue-137 regression;
  mirrored as a unit test in `io::diff`). An explicit `A..B`/`A...B` **range** is
  forwarded to git untouched (the escape hatch to raw two-dot). A base with **no
  common ancestor** (disjoint history) has no merge base, so the diff falls back
  to a two-dot diff against the ref and stays reviewable rather than erroring
  (`diff_base_unrelated_history_falls_back_to_two_dot_diff`, mirrored in
  `io::diff`). Backend internals (named ref → merge-base, range pass-through,
  unknown-ref falls back to a two-dot diff that surfaces git's own error,
  disjoint-history fallback) are also unit-tested in `io::diff`. The full base
  matrix is exercised: explicit
  `--diff git --diff-base`, a commit SHA, a tag, a plain ref (three-dot; includes
  the uncommitted worktree, ignores stale base drift), a two-dot range
  (commit-to-commit, excludes the worktree), a three-dot range (merge-base,
  excludes the base branch's own commits), additions+deletions across files,
  per-rule diff scoping, `--cwd` as the git root, a base equal to the tip (nothing
  changed → every rule skipped, no harness call), and the changed-file narrowing
  against a base (a file unchanged vs `main` is dropped while the changed one is
  judged — `diff_base_intersection_drops_files_unchanged_vs_the_base`).
- A config `diff_base:` sets the default base for `--diff` without the flag: bare
  `--diff` reviews vs the configured branch, the `--diff-base` flag overrides the
  config value, and `diff_base` is inert without `--diff` (it only tunes the
  base, never enables diffing). It is a cwd-and-up session setting (a subtree
  config never retunes it — unit-tested in `io::configfs`), and its merge
  precedence + provenance are unit-tested in `domain::config`.
- `--config` replaces nested upward discovery and is repeatable (first entry
  supplies the top-level scalars, the rest contribute rules/agents); `config
  --config` honors a relative path resolved against `--cwd`.
- Config files *nest* in both directions. **Up:** discovery walks from `--cwd` to
  the filesystem root and merges **every** config it finds (one per directory),
  nearest first, so a local config beside the target files, a project config above
  it, and a user-level config higher still layer together — the most-local config
  is the include root and wins each top-level scalar, every config contributes its
  rules, and a more distant config fills only the gaps (a project `oneharness.model`
  fills through when the local config leaves it unset). **Down (cascade):**
  discovery also walks into `--cwd`'s subtree, and a subdirectory's config governs
  *its own* files — its `files` globs are rooted at that directory (a `frontend/`
  config's `*.txt` reaches `frontend/`'s files, never a same-extension file outside
  it), while resolved paths stay relative to `--cwd`. A subtree config scopes
  *rules*, not session settings (model/timeout/template/rationales come from
  `--cwd`-and-up only); its agents and rules are still contributed. Discovery
  succeeds when only a subtree config exists (no config at `--cwd` or above).
  Explicit `--config` replaces the whole walk with no cascade (globs rooted at
  `--cwd`).
- Nested-discovery edges: a subtree rule's *own* `files` glob roots at the subtree
  directory (a per-rule `*.md` reaches that subtree's markdown, not a `.md` above
  it), proving per-rule `files` scope like the config-level default; running
  from a directory whose only config is in a subtree lints that subtree (not a
  ConfigNotFound); and two sibling subtrees that define the same rule name without
  `override` is a clear exit-2 "duplicate rule name" error (one namespace across
  the whole tree, never silent last-writer-wins).
- The cascade is **relevance-gated by the linted files**: with explicit `FILES`,
  (a) a subtree rule judges only the passed files under its own directory — a file
  outside its scope is never in its prompt (the "consolidated up from each leaf"
  scoping); (b) a subtree config is loaded only when a passed file lives under it,
  so each subtree's rule joins the run only for its own area, and (c) an unrelated
  subtree's config is not loaded at all — so two sibling subtrees that share a rule
  name don't trip the duplicate-name error when you lint just one of them. A bare
  run (no `FILES`) keeps the full cascade.
- **A rule set several subtree configs include** (`shared_rule_sets.rs`): over
  two sibling folders that include one shared set (one directly and through an
  intermediate set, a diamond along its chain; the other through the
  intermediate only), each with its own `files.include`/`exclude`, a third
  folder that includes nothing, and a root file, `rules --files` and `--plan-only`
  apply the shared rules to both including folders' files and no other, with
  each folder's exclusions holding in that folder only and an `ignore-file` in
  one folder dropping that file alone. `lint` hands each shared rule exactly
  those files in one judge call and reports it once. `check-ignores` scans
  exactly the files `rules --files` reaches, and `rules --files` and
  `--plan-only` map each folder's files to the same rules whether the folders
  are linted together or each alone; `rules --diff` and `--diff --plan-only`
  give the shared rules the changed files of both folders, and a move between
  the two folders stays a rename while one in from a non-including folder is
  reviewed whole. An `override: true` in one including folder extends the one
  merged rule for both folders' files. An agent the shared set declares serves
  its rules in both folders (no subtree-agent leak), while a shared rule on an
  agent only one including folder defines is the exit-2 leak error, before any
  judge call; `config --sources` traces the
  rules to the set and lists each reference to it once, a setting of a set that
  a subtree reaches before the session config traces to the set, a second
  including folder moves `llmlint fingerprint`, and one rule name
  declared by two different sets that sibling folders include is still the
  exit-2 `duplicate rule name` error, before any judge call.
- `--cwd` drives both config discovery and the directory forwarded to oneharness
  as its `--cwd`.
- `--rule` and `--agent` filters limit which rules run: `--rule` is repeatable
  (selects exactly the named rules) and `--agent default` targets the
  unassigned rules. A valid-but-empty selection (real names that don't
  intersect) exits 0; a `--rule`/`--agent` name that matches nothing in the
  config is a clear exit-2 error listing the available names — even when mixed
  with a valid name — so a typo isn't a silent false green; rules with no
  matching files are skipped. The two unknown-name journeys assert an empty
  `LLMLINT_MOCK_SPAWNLOG` against a resolving control, so a typo demonstrably
  costs no *process spawn* — not even the `--version` pre-flight.
- `--timeout` is forwarded to oneharness; a config `oneharness.timeout` is
  forwarded when no CLI flag is given; `schema_max_retries` is forwarded as
  `--schema-max-retries`; the oneharness `model` is forwarded, with a per-agent
  `model` overriding the global default; every oneharness config is its own
  `--config`, lowest layer first — config entries (plugins and ancestor configs
  beneath nearer ones, duplicates at their nearest position), then
  `LLMLINT_ONEHARNESS_CONFIG`'s platform-`PATH`-separated paths, then the flags —
  with one file's argv pinned byte for byte, and several files refused with exit 2
  below the layering floor (running nothing) while one file still runs down to
  `MIN_VERSION`; `--oneharness-bin` resolves from the env, and a config
  `oneharness.bin` resolves the binary with no flag or env at all.
- Rationales (on by default): the generated schema requires each rule to emit
  `name` -> `rationale` -> `holds` -> `violations` in that order, with `name`
  pinned to the rule, and the default template renders the rationale guidance
  into the prompt (absent under `--no-rationales`); the human report
  shows a rule's rationale for every failure by default and for every evaluated
  rule at `-v`, and `--format json` carries it (name-first) for every rule.
  `--no-rationales` and config `rationales: false` (with no flag) both drop
  `rationale` from the schema and the report — and llmlint suppresses a rationale
  even when the harness leaks one; a CLI `--rationales` overrides config
  `rationales: false`; a per-rule `rationale` overrides the session default in
  both directions within one batch (opt-in under a disabled session, opt-out
  under an enabled one). For a multi-judge rule, the report and `--format json`
  itemize *each* judge's result (`held`/`violated`) and rationale — at every
  failure and for every evaluated rule at `-v` — so judge disagreement is
  visible, not collapsed to one representative.
- Placeholder rationales (`placeholder_rationale.rs`): a requested `rationale`
  carries `not: {pattern}` with the effective `rationale_placeholder_pattern`
  and a description saying a placeholder is refused, asserted via the dumped
  schema — the built-in default unconfigured (and no key added to `llmlint
  config` output), a configured value (traced by `config --sources` and
  `where`), `LLMLINT_RATIONALE_PLACEHOLDER_PATTERN` over the file, the root's
  value over a plugin's (and a plugin's when the root leaves it unset), the
  nearest config to the working directory over an ancestor's, `""`
  leaving the rationale as before, and a rationale-free rule (per-rule or
  `--no-rationales`) carrying no refusal. An invalid regular expression stops
  `lint`, `validate` and `config` with exit 2 naming the setting and value, and
  `lint` spawns no harness, from the file or the env (and `fingerprint` refuses
  an env-set one too). `fingerprint` (and
  `--judgment`) is one digest unset and spelled at the default, another for a
  different pattern or `""`. The re-ask and the exhausted-retries error are
  oneharness's, driven by the real-oneharness tier.
- Relevance gating: a rule with a `relevance` condition makes the judge decide
  applicability first — its schema inserts a `relevant` boolean between the
  `rationale` and the verdict, requiring `holds` only via an if/then on
  `relevant == true`, and the default template renders the relevance guidance +
  the per-rule condition (absent for always-evaluated rules). A judge ruling a
  rule not relevant reports it distinctly (a dim `N/A … (not relevant)` line at
  `-v`, its own `not relevant` summary segment, `outcome: "not_relevant"` in
  `--format json`) and exits clean — never conflated with a pass; a relevant
  rule still evaluates its verdict normally. `relevance: false` disables a rule
  deterministically (reported not relevant with no oneharness call at all). For a
  multi-judge conditional rule, relevance is decided by majority first (a majority
  of not-relevant judges skips the verdict, the lone violation never failing the
  build) and otherwise the verdict is tallied over the relevant judges only (the
  held fraction is `held/relevant`, not `held/total`); the per-judge breakdown
  shows each judge's `not relevant`/`held`/`violated`. An empty relevance
  condition is a deterministic config error (exit 2).
- Line attribution: a rule with `require_line_attribution: true` makes the
  generated schema mark each violation's `file`/`line` **required** (so oneharness
  re-prompts the judge to localize the whole batch in one turn), asserted via the
  dumped schema (a plain rule's violation items stay optional); the default
  template renders the line-attribution guidance + the per-rule "Every violation
  must cite a `file` and `line`." marker (absent when no rule opts in). A failing
  opted-in rule whose violation carries a file+line passes through as a normal
  failure (exit 1); one whose violation lacks them is a clear exit-2 error that
  batches the rule's unlocalized messages — surfaced in both the human report and
  the `--format json` `errors` array — so an unlocalized violation is never a
  silently-imprecise pass-through. The pure backstop (which failing/opted-in
  violations are unlocalized, with the batched message) is unit-tested in
  `domain::attribution`. What the *prompt* says is a property of the shipped
  template, not of a run, so it is pinned in `domain::template` against the real
  embedded asset across every on/off combination of its three conditional blocks:
  the **completeness** requirement (report every distinct violation in this
  response) governs every rule, so it must render even when no rule opts into
  line attribution; the line-attribution section is scoped to citation alone; and
  the rationale guidance splits by verdict. The end-to-end half of that is the
  `init --with-template` journey above, which reads the same instructions out of
  the config the CLI writes — no oneharness, so neither half has to inspect a
  mocked boundary.
- Every top-level setting also has a CLI override that wins over the config:
  `--model`, `--schema-max-retries`, and `--prompt-template` (a file whose
  contents replace the config's template) are each asserted to override their
  config counterparts. Across plugins, the nearest config to the root wins for
  top-level scalars (template, files, oneharness, rationales) and a deeper plugin
  only fills what shallower configs left unset — asserted end to end via
  `llmlint config` on a root -> mid -> leaf chain.
- `llmlint config --sources` adds a `sources` block tracing each item back to
  where it is defined so it can be found and edited: every agent and every
  top-level setting to their single (first-writer-wins) source, and every rule to
  its definition site plus — because an `override` resolves field by field — a
  per-field map of any field whose value came from a *different* file (the file
  to edit for that field). It is opt-in: a bare `config` omits the block (the
  default stays lean), asserted alongside `--sources` adding it. The full trace
  is asserted end to end over one root + local-plugin + bundled-URL run: a root
  rule -> its file, a bundled-plugin rule -> its URL, a plugin-only agent and
  setting -> the local plugin file, `version`/`rationales` -> the root file, and
  a rule defined in the plugin whose `judges` an `override` pulls to the root
  file (`fields.judges` -> root, `source` -> plugin).
- `llmlint where <path>` is the focused single-item lookup: it prints exactly one
  source (path or plugin URL) and nothing else, for scripting. Asserted that a
  dotted and a non-dotted setting, an `agents.<name>`, a `rules.<name>`, and a
  `rules.<name>.<field>` (an overridden field -> the file that set it; an
  un-overridden field and `name` -> the definition site) each resolve, that a
  rule from a remote plugin resolves to the plugin URL verbatim, and that `where`
  honors `--config`/`--cwd` like the other commands. Failure/recovery: every
  error branch exits 2 with an actionable message — unknown rule and unknown
  agent names list what's available, an unknown rule field lists the valid
  fields, a real setting left at its default says the built-in default applies,
  and an unrecognized path shows the accepted forms — plus the shared load
  preflight (no config found, a structurally invalid config) surfaces through
  `where`'s own entry point.
- `llmlint rules` (`rules.rs`) lists the rules that would judge some paths,
  before they exist. Over a fixture with an unscoped rule, a one-directory rule,
  a rule whose own exclude glob narrows it, a switched-off rule, a local-plugin
  rule, a session `files.exclude` and two framed agents (plus one no match uses),
  `--files` over paths that do not exist lists exactly the matching rules with
  name, description, agent and per-rule paths, each judging agent once with its
  framing; an excluded-only path adds no rule; `--format markdown` renders the
  same set. Parity with `lint` is asserted against the prompts the mock harness
  recorded: a named gitignored file, and a root + nested-config tree (root
  `files.include`/`exclude`, nested rules added and switched off, one by
  override) run from the root and from the subdirectory — then the same paths
  deleted list the same rules. `--diff <base>` over a commit that adds, changes
  and deletes files equals `--files` over the added and changed paths. It runs
  with an empty `PATH` and no harness config and spawns nothing; the printed JSON
  is checked key-for-key against the schema `RulesDocument` derives and
  round-trips through it. Also: `--cwd` and `-c` (which drops the nested
  config and its override); `LLMLINT_FILES_INCLUDE` narrowing only
  session-scoped rules, and `LLMLINT_FILES_EXCLUDE` plus repeated `--exclude`;
  the `--diff` base from the flag > `LLMLINT_DIFF_BASE` > config `diff_base` >
  `HEAD`, an `A..B` range, and a rename listing only its new path; a whole-file
  `ignore-file` dropping only the rule it names (matching `lint`); Markdown with
  and without framing, headings in a framing or description demoted, backtick
  and tilde fences left alone (one kind never closing the other), and no match; JSON by
  default when piped and Markdown on a terminal (Linux, under `script`).
  Failure: neither `--files` nor `--diff` (or both), an unresolvable diff
  base, an invalid config (a rule naming an undeclared agent), a malformed
  `LLMLINT_*` override, and a malformed ignore directive in a named file (a
  reason-less `ignore-file`, refused with `lint`'s own diagnosis rather than
  honored), exit 2.
- Source tracking × nested discovery (the intersection): over a tree with an
  ancestor, the run cwd, and a subtree config, `config --sources` and `where`
  trace every rule to its own file (a subtree rule to the subtree config), settings
  to the cwd-and-up writer, and a descendant-only setting (`oneharness.timeout` set
  only in the subtree) neither takes effect in the merged config nor appears as a
  setting's source — proving a leaf scopes rules without retuning the run or
  polluting provenance. Field-level provenance also spans the directory tree: an
  ancestor's base rule overridden at the cwd config resolves with the merged value
  (`judges` 3), its definition tracing to the ancestor and the overridden field to
  the cwd file (via both `config --sources` and `where rules.<name>.<field>`),
  while a subtree agent traces to the subtree config.
- An agent's `harness` is forwarded as `--harness`; leaving it unset omits the
  flag so oneharness falls back to its own configured default harness.
- Every `run` carries `--mode read-only` (llmlint judges, never edits) and
  `--format json`, asserted via the dumped arg vector. The minimum-version gate
  (`oneharness::MIN_VERSION`) is exercised both ways: `doctor`
  and `lint` reject a too-old oneharness with a clear exit-2 "too old" error (the
  mock's reported version is driven by `LLMLINT_MOCK_VERSION`), a version string
  with no parseable number is a distinct exit-2 "could not determine" error, and
  `lint`'s gate fires *before* any judge runs (no oneharness `run` is recorded).
- The rendered system prompt is delivered by file, not inline: every `run` passes
  `--system-file <path>` and never `--system` (asserted via the dumped arg
  vector), so a large briefing — rules + per-file applicability + inlined diffs —
  can't trip the OS single-argument limit. A system prompt driven well past that
  limit (a rule description of ~240 KiB) still completes cleanly (exit 0, no
  "Argument list too long"), the regression for the inline-argv E2BIG failure.
  The mock reads the system back from `--system-file` (as real oneharness does),
  so the `LLMLINT_MOCK_DUMP` content assertions prove the by-file delivery carries
  the exact rendered prompt.
- Inline `llmlint: ignore[rule, ...] <reason>` (line-scoped),
  `llmlint: ignore-file[...] <reason>` (file-scoped), and the block-scoped pair
  `llmlint: ignore-block[...] <reason>` / `llmlint: ignore-end[...]` (the close
  names the same rule(s) and needs no reason) directives in target files pass
  validation when well-formed (in any comment style; a prose mention of the
  marker is not a directive), and the default prompt documents the line/block forms
  (as a backstop) — the file-scoped guidance is dropped since llmlint enforces it.
  **Honoring is now deterministic, done by llmlint — for `ignore-file` up front in
  the *planner*, for line/block ignores after the judge answers:** an
  `ignore-file` drops the file from that rule's effective scope before the judge
  runs — the file is never presented for that rule (when it is the rule's only
  file the rule is reported **ignored**, never judged; when the file is every
  declaring rule's ignore it leaves the prompt entirely, recorded as an
  *excluded* file in the plan); a line `ignore` drops a violation on its own line
  or the one below but not an uncovered line; an `ignore-block`…`ignore-end` drops
  violations inside the span but not outside it. Their *structure* is still enforced
  deterministically: a directive with no brackets, an empty rule list, an
  unknown/invalid rule name, or (where one is required) no reason is a clear exit-2
  error located as `file:line:`. Block pairing
  is checked deterministically too: an unclosed `ignore-block` (reported at its
  opening line), an `ignore-end` with no matching open block, and re-opening a
  rule already in an open block are all exit-2 errors. Scope and timing: only
  resolved *target* files are scanned (a malformed directive in an excluded file
  is ignored), the known-rule set is the full config (a directive may name a
  configured rule this run didn't `--rule`-select), and every malformed directive
  across files reports in one error *before* any judge runs (no wasted oneharness
  call). The finer parsing variants (invalid rule name, unterminated bracket,
  multiple problems on one directive, block-comment-terminator stripping,
  per-rule block tracking with overlapping/independently-closed blocks,
  binary-file skip) are unit-tested in `domain::ignore` / `io::files`.
- `check-ignores` runs that same structural validation as a **standalone,
  model-free command**: wired with no `--oneharness-bin`, it never spawns a
  harness yet validates well-formed directives (exit 0, "ignore directives OK")
  and rejects malformed ones (exit 2, located `file:line:`, all problems in one
  error) — proving it belongs in the fast static-check loop. It shares `lint`'s
  file resolution, asserted for parity: explicit `FILES` scope the scan (a
  malformed directive in an unlisted file isn't caught), a `relevance: false`
  rule's files are skipped just as the lint pre-flight skips them, a binary
  (non-UTF-8) file in the target set is skipped not failed, the known-rule set
  is the full config, `-c/--config` replaces upward discovery, `--cwd` is the
  discovery + glob root, and an invalid config is a clear exit-2 error before any
  scan. Parity holds under **nested discovery** too: a subtree config's rule
  scopes the scan to its own directory (a malformed directive in the subtree is
  caught and located; a same-extension file above the subtree rule's scope is not
  scanned), so the fast static loop and the full run resolve the same files. The
  same relevance-gating applies: an explicit file outside a subtree never pulls
  that subtree's directives into scope, while passing a file under it does.
- **Plan explanation + `--plan-only`.** The planner builds a readable account of
  how judge runs are batched (agents → judge indices → batches, each batch's rule
  set + effective file union, and any files excluded because every declaring rule
  `ignore-file`s them), plus the rules left unjudged with their reason (no files /
  all files ignored). Its header states the **actual lint set** ("linting N
  file(s)", the distinct union across batches), and under `--diff` it names the
  files that matched the globs but were dropped as unchanged/deleted vs the base
  ("N file(s) matched globs but excluded … (--diff): …") — so the smaller lint set
  is explained, not a mystery (`plan_only_under_diff_states_the_lint_set_and_names_excluded_files`).
  `--plan-only` prints it and exits with **no harness call and
  no history write** (proven by running via `bare`, without `--oneharness-bin`,
  and asserting zero records — then, wired to the mock, by an empty
  `LLMLINT_MOCK_SPAWNLOG` against the identical command *without* `--plan-only`
  as the control) — a zero-cost way to debug batching. At `-v` the same
  explanation is **narrated up front — before the judges run** (to stdout, then the
  results follow, asserted by `verbose_run_narrates_the_plan_before_the_results`),
  not appended after the report; it is embedded in `--format json`
  under `plan`, and thus persisted in the history record. A rule whose every file
  is `ignore-file`d is reported as **ignored** (its own `IGN` line at `-v`, its own
  `ignored` summary segment and JSON count, exit 0) — distinct from an incidental
  skip; a rule that keeps other files is still judged over them while the ignored
  file is excluded from the prompt. **Token-weighted batching** is proven through
  `--plan-only`: rules over interleaved scopes are regrouped so shared files are paid
  once, and the output names the reuse (`grouped: shares …`) plus the token
  counterfactual (`batching: ~N file tokens billed …; per-rule exposure ~…`). The
  cost model's core guarantee — that `Model::assign` reaches the **true minimum
  objective** — is enforced in `domain::cost` by an independent brute-force oracle
  run across a broad table of item/file/weight shapes and every batch size, plus a
  heuristic-fallback validity check for oversized inputs. Under `--diff`, a
  contiguous run of changed
  lines wholly covered by an `ignore-block` (for the only applicable rule) is
  replaced with an omission marker in the prompt, while an adjacent non-ignored
  change is kept in full (asserted via `LLMLINT_MOCK_DUMP`); the finer diff-parsing
  variants (run splitting, single-line vs span wording, pure deletion, unparseable
  header) are unit-tested in `domain::diffmodel`.
- `init` scaffolds a config (and `--with-template`, `--output`, `--global` via
  XDG or the HOME fallback), refuses to clobber without `--force`; `init` then
  self-lint is clean. `--with-template` is also where the shipped judge
  instructions are asserted end to end — the emitted config is the one
  user-facing surface that carries the prompt verbatim, so it pins that the
  starting template demands a *complete* violation list, judges rules
  independently, enumerates in a violating rationale, and scopes line
  attribution to citation alone. The scaffold leads with a `# yaml-language-server: $schema=…`
  modeline pointing at the published config schema (`assets/llmlint.schema.json`,
  pinned to `domain::config_schema::build()` so it can't drift from the model).
- `config` prints the merged config + sources and rejects an invalid config;
  `doctor` reports the oneharness version and fails clearly when it is missing or
  older than the minimum required for read-only mode. `doctor --probe` makes a
  real tool-using harness call (driven by the mock) and reports **ok** when the
  tool executed inline; the default `doctor` (no `--probe`) makes no harness call.
- Deferred-tool diagnostic (issue #142): when the harness defers a builtin tool
  instead of executing it, oneharness (since 0.3.21) reports
  `failure_kind: "tool_deferred"` (mock: `LLMLINT_MOCK_DEFERRED=1`). Both `lint`
  and `doctor --probe` surface a **specific** actionable error naming the
  deferral and pointing to a standalone shell / CI — never the generic "failed
  schema validation" / "no structured output" the issue describes.
- Sibling oneharness resolution (the uv-tool/pipx layout: both binaries copied
  into one venv-style `bin/`, only llmlint reachable): with no override and no
  oneharness on PATH, `doctor` resolves and names the binary beside the llmlint
  executable and `lint` runs through it end to end; with oneharness on PATH,
  PATH wins over the sibling (doctor prints the bare `(oneharness)`).
- `--format json` is a stable machine contract: a passing run lists rule names; a
  failing run carries `summary` counts and located `violations` (exit 1); a
  run-error carries the `errors` array (exit 2).
- Results logging (on by default): every `lint`/`lint-config` run writes one JSON
  record (metadata + the full report — summary/rules/errors) under an
  auto-generated, time-sortable id, and prints a ``See full results with `llmlint
  history <id>` `` hint to **stderr** (stdout stays the clean report/JSON channel).
  A run that could not complete is logged too — the record carries `exit_code` 2
  and the non-empty `errors` array — and a multi-judge rule's per-judge breakdown
  is recorded and shown. `history` (no id) lists recent runs (`--limit` truncates,
  newest first); `history <id>`/`history latest` shows a run's full results —
  including the located violations and skipped rules the terminal report omits;
  `--status`/`--rule` narrow to part of a run (an unknown `--status`, and a filter
  with no id, are exit-2 errors); `--path` prints just the record's file path (or
  the history dir when listing); `--format json` emits the raw record (or a JSON
  array of run summaries when listing); an unknown id — and `latest` on an empty
  store — are clear exit-2 errors, while a bare listing of an empty store reports
  it (exit 0). `history.enabled: false`, `--no-history`, and `LLMLINT_NO_HISTORY=1`
  all suppress logging (no record, no hint); `history.max_runs: N` prunes a repository to the
  newest N records (0 is a config error); an explicit `--dir`/`LLMLINT_HISTORY_DIR`
  redirects where records go and are read from. The e2e harness points
  `LLMLINT_HISTORY_DIR` at a per-project temp dir so runs never touch the real user
  data dir; the store, id/timestamp generation, and the record shape are
  unit-tested in `io::history`, the config model + provenance in `domain::config`,
  and the record rendering/filtering in `commands::history`.
- Run labels (the README's "Labelling runs" is the contract): the journeys
  `labelled_runs_are_recorded_pointed_at_and_filtered_in_history`,
  `filtered_history_applies_limit_after_the_filter`,
  `env_labels_label_a_run_and_a_flag_overrides_the_same_key`,
  `an_invalid_label_exits_2_before_judging_and_records_nothing`,
  `a_non_utf8_llmlint_labels_exits_2_and_records_nothing`,
  `ungrammatical_labels_in_a_stored_record_are_not_trusted`, and
  `label_docs_restate_the_grammar_and_pointer_they_document` drive each part of it
  through the binary; the grammar's boundary vectors are unit-tested in
  `domain::labels`.
- Failure/recovery: missing config, malformed config, and each deterministic
  validation error — duplicate rule names, an even `judges` count, an invalid
  rule name, an empty description, an empty relevance condition, `judges: 0`,
  `batch_size: 0`, and a rule referencing an unknown agent (exit 2);
  schema-invalid, missing-structured,
  unparseable, empty-results, and bad-verdict-shape oneharness output are
  surfaced (exit 2).
- Fallback mode (issue #146), all four selection branches: when oneharness runs a
  fallback chain and the primary harness is skipped as unavailable (listed first
  in `results`), llmlint reads the winner named in `fallback.ran` — not
  `results[0]` — so the run passes (`LLMLINT_MOCK_FALLBACK`); the winner's actual
  verdict flows through (a violation still fails with `file:line`, exit 1, via
  `LLMLINT_MOCK_VERDICTS`); an absent `fallback.ran` falls back to the first entry
  that answered (`LLMLINT_MOCK_FALLBACK_NO_RAN`); and a whole-chain failure
  (nothing ran) errors naming every attempted harness rather than one skipped
  harness's "no structured output" (`+ LLMLINT_MOCK_NO_STRUCTURED`, exit 2).
- **`llmlint fingerprint`** (`fingerprint.rs`), against real config files and the
  stand-in's `config` subcommand: one digest (64 lowercase hex + newline, exit 0)
  for two copies of a project at different paths — also with `--cwd` and an
  `ONEHARNESS_*` path inside each checkout given absolutely — and for two
  `--oneharness-bin`/`LLMLINT_ONEHARNESS_BIN` paths to the same stand-in; a new
  digest for a changed local rule, prompt template, `--model`, the harness model
  in the discovered file, in a named file, and in either's `extends` parent, an
  `ONEHARNESS_MODEL` override, a changed confidentiality-domain declaration field
  or `domain_replacements` entry (a report with two domains and two replacements
  is admitted — fingerprinted, its `lint` run to a verdict — and an unchanged one
  is one judge; so is a report with no domain declared, whose `domains` is `{}`
  and `domain_replacements` is `[]`), an explicit `-c` config (the discovered one named
  explicitly is the same judge), `--schema-max-retries` (one value from flag, env
  or config is one judge), `--no-rationales` (`--rationales` equals the default,
  and the flag beats a config), the order of layered harness configs (one layer
  list from flags, config or `LLMLINT_ONEHARNESS_CONFIG` is one judge; several
  below the layered floor are refused), `max_prompt_chars` (one bound from the config,
  `LLMLINT_MAX_PROMPT_CHARS` or `--max-prompt-chars` is one judge; the default
  written out equals unset), the version oneharness reports (one `lint` would
  refuse as too old is a failure), and a `@1` plugin resolving to a newer version
  with identical rules; a harness path under `HOME` is the same judge for any
  `HOME`; an include set supplied by `LLMLINT_FILES_INCLUDE` hashes the same as
  the same set in the config (the env override reaches each rule's scope), and
  `LLMLINT_FILES_EXCLUDE` changes it; and an unset history block hashes the same as one whose recording-only
  fields were all removed (the hashed JSON is key-sorted, so removal order never
  shows); the recording-only history settings of both tools change
  nothing; the spawn log holds only `--version` and `config`, never `run`; an
  invalid config, an unresolvable plugin, an unreadable/invalid harness config, a
  malformed `oneharness config` report (`LLMLINT_MOCK_CONFIG_REPLY`: not JSON, not
  an object, no `config_files`, a setting that is not `{value, source}`, a
  `domains` entry that is not a table of declarations, or a
  `domain_replacements` entry that is not a list of replacements — stderr
  naming the offending entry) and an absent oneharness each exit non-zero with
  nothing on stdout. The real `oneharness
  config` shape is held by the real-oneharness tier. llmlint's own
  version is proven by the separate `fingerprint-version` project's
  `version-proof` target, which builds a second binary and so runs outside the
  gate tiers, in the `Fingerprint version` workflow (`just test-fingerprint-version`).
- **`llmlint fingerprint --judgment`** (`fingerprint_judgment.rs`), against the
  stand-in reporting `answer_settings` (version 0.38.2+): one digest across
  routing-only harness edits each of which moves the default digest (an added
  `unset_env`, a changed `billing`, an unreached variant, a reordered chain, an
  unselected domain declaration, an `ONEHARNESS_TIMEOUT` override) and across
  reported oneharness versions; one digest whether the same settings come from a
  discovered file, an `extends` layering, `oneharness.config`,
  `--oneharness-config` or `LLMLINT_ONEHARNESS_CONFIG`, at any path, while
  `--format json` lists the differing files; a new digest for a changed rule,
  effective config, prompt template, `--max-prompt-chars`, `--no-rationales`,
  `--model`, a candidate's model, reasoning, mode or args, an `ONEHARNESS_MODE`
  override, and a `@1` plugin resolving to a newer version. A oneharness without
  `answer_settings` exits 2 with nothing on stdout, naming the release needed; a
  malformed `answer_settings` is refused by name. A report entry llmlint does
  not know (a newer oneharness's addition) is read, not refused: the default
  digest hashes a plain one as reported (moving with its content only) and a
  `{value, source}`-shaped one by its value, `--judgment` ignores both, and a
  known setting of the wrong shape is still refused by name. llmlint's version is held out
  (and the default digest pinned) by the `fingerprint-version` project.
- **Prompt-size-bounded batching** (`prompt_size.rs`). With every prompt logged
  (`LLMLINT_MOCK_PROMPTLOG`) and read back from its target-file list and `Scope:`
  lines: a `--diff` over the bound is judged in several calls, each at most the
  bound, every rule shown every file it selects exactly once, verdicts unchanged
  from the unbounded run; a file whose diff alone is over the bound (a table with
  hundreds of small hunks) is judged in parts, each within the bound, cut only
  between hunks, packed so no two adjacent parts would fit one prompt, every hunk
  judged once and in order, the same parts on a rerun and named in the plan — it
  passes when every part passes and fails, with exactly that part's violation,
  when one part fails; a single hunk over the bound is cut at lines, every part
  re-headered so each added row and each trimmed ignore-block run sits on its
  true file line, and the JSON plan gives each part's `diff_part` (none on the
  unsplit call beside it), and `llmlint history` reads that run back as a
  schema-version-2 record keeping every part (an unsplit run's record has no
  version stamp and no part); a part ending on a hunk the bound cannot hold is
  filled with that hunk's first lines, and a file with no final newline keeps
  each `\ No newline` marker under its line; a file one of whose diff lines cannot fit beside the
  prompt's overhead is an exit-2 `ERROR` naming the file, its size, the bound and
  the remedy, and no prompt over the bound (nor carrying it) reaches the harness; `--max-prompt-chars` overrides
  `max_prompt_chars` both ways and `LLMLINT_MAX_PROMPT_CHARS` (which itself
  splits); a corrective re-ask that would exceed the bound is not sent (control:
  unbounded, it is) and the deterministic cleanup still decides the verdict; a
  relevance-conditional rule split across calls casts one vote, relevant when any
  part found it so, its rationale joining the agreeing parts'; a `judges: 3` rule
  split across calls gets exactly three votes, each judge's parts merged (a fail
  in one part of judges 2 and 3 is two failing votes, not two of nine); an
  ancestor config's `max_prompt_chars` is inherited and a nearer one wins; a
  conditional rule not relevant in any part stays not relevant (rationales
  joined); a change whose every file is over the bound sends no prompt, exits 2
  with one error per file, and plans 0 judge calls; `--plan-only` shows
  the split with no harness spawn (control: the same run spawns it); a zero bound
  from the config, the flag or the env var is exit 2. Without `--diff` a file
  over three times the bound beside a small one is judged in several calls of its
  lines, none over the bound, each inlining a consecutive run of the file's real
  numbered lines, packed so no two adjacent parts fit one call, every line once,
  the same ranges on a rerun and named in `--plan-only`, while the small file is
  one call by name, and the JSON plan and the version-2 history record name
  each call's line range; a custom template that only names its files still
  sends several bounded prompts covering every line once (llmlint appends each
  part's lines), and failing in one of its parts fails the file as one vote;
  every part passing passes it as one vote, and failing in
  exactly one part fails it with that part's violation; a file holding one line
  too long for any part is an exit-2 error naming it, no call carrying it, its
  small sibling still judged; a bound its prompt's overhead alone exceeds
  refuses it by name, with no call.
- **A judge reply answers exactly its batch** (`judge_reply.rs`). Under `--diff`
  with two selected rules — the workload at which 0.4.10 exited 0 on each of
  these — a schema-valid reply of `{}`, one holding only one rule, one naming
  only an unselected rule, and (`judges: 3`) a run where only the first call
  answers each exit 2, with an `ERROR` naming every rule left without a verdict
  (once per call that left it) and the unselected rule; the stray verdict is
  dropped, never tallied. A reply answering both rules still exits 0 on two
  passes and 1 on a fail. The replies are scripted with `LLMLINT_MOCK_REPLIES`.
- **The document schemas** (`schema.rs`). `schema NAME` prints each document's
  committed golden byte for byte with nothing on stderr, reading no config (a
  broken one beside it changes nothing); with no name it prints the bundle, whose
  types say what each document's own schema says; an unknown name is exit 2 with
  nothing on stdout, listing the names.
- **What a run records** (`recorded_runs.rs`). `history run` lists every rule in
  force with its file and line, those skipped or not selected included, and an
  override names both files; a rule no judge answered for is `errored`. `rules
  --all` answers with no history, and a rule and a repository last judged long ago
  stay listed. A run is found by `ONEHARNESS_HISTORY_LABELS` and by its session. Ids
  of one second differ in their random end, and everything names `local`. A
  directory given by `--history-dir` is a history of its own for every question. A
  store in a newer form is refused by every command, naming the version that reads
  it, and not a byte of it changes; the lint itself still reports.
- **One rule's history** (`rule_history.rs`). Two repositories fetching one rule set
  over HTTP share a rule, and a third's own rule of the same name stays apart; each
  evaluation carries its change, committed or not, and the patch reads back whole.
  The same file from its own checkout is the same rule. Wordings that alternate
  name the one judged by, in the document and in each row of the text. The strip
  says how many of how many it shows, and "N of M failed" counts passed and failed.
- **A rule's `metadata.docs`** (`rule_metadata.rs`). Docs of every JSON type come back
  as written, key order and last digit included, from `rules --all`, `config` and a
  past run read back after the config changed; a rule without them has no `metadata`.
  A key beside `docs`, in a config or a plugin, is exit 2 naming the rule and the key.
  Changing or removing docs moves no prompt, wording digest or fingerprint, where a
  changed description moves each; a verdict kept by fingerprint is reused, and the
  rule stays one version. An override replaces docs whole and is listed, or keeps them.
- **Keeping and removing** (`retention.rs`). 112 runs ending eight at a time are all
  kept; a torn or foreign file is passed over; a deleted index changes no answer.
  An older llmlint's record shows as outcomes only, and outlives its own file.
  Usage is the bytes on disk; a prune without `--yes` changes nothing and says
  exactly what `--yes` then removes, by id, date and count, keeping what another run
  shares; a run already gone is no error. A limit is one repository's. Each history
  setting is given by flag, environment and config, each layer lifting the one
  below, and `where` names the layer; `lint-config` records by them too. Under
  `umask 000`, and in an older llmlint's open directory, nothing is open to others.
- **Links that cannot be had** (`history_links.rs`): no onevcs, one without `link`,
  one that fails, answers nonsense or too little, or never answers. The whole answer
  comes with one stated reason, and an origin's credential is nowhere.
- **One answer to a question** (`query_parity.rs`). Every question, order and filter
  gives one document on the command line and from `llmlint::history::History`, valid
  under its schema. Over 155 known evaluations a cursor gives each exactly once,
  whatever the page size, by default within 90 days and by dates beyond them.
- **Discovery plugins** (`discovery_plugins.rs`, over `tests/discovery-plugin/`). After
  a refresh, by command, by `--refresh` or from Rust, a plugin's runs and a rule no
  run has judged are in the overview, runs, rules and rule answers, one shared rule
  has one history, `--discovered-by` narrows each, and a diff and a conversation read
  back as given. With none registered no text or document shows a sign of one and
  `--refresh` changes no byte. Each kind of failure leaves what was there and names
  itself, once; what the plugin wrote to standard error is nowhere. Two that hang are
  waited out together, for the real 30 seconds, while every question answers as before
  and starts nothing, and nothing they started is left, nor after Ctrl-C, SIGTERM or a
  closed terminal, nor by one that answered; one that escapes with the answer open is
  not waited for. Paths that
  are a pipe nobody writes to are never opened and a real session never read. A run
  given three ways counts once; ids and files only their own machine has stay apart.
  Prune refuses a plugin's run; taking an entry out of the config deletes its index,
  and leaving it out of a call does not. A refresh goes on from the last cursor, a
  torn answer moves nothing, a damaged index is asked for again, and one out of time
  says there is more. Flag, variable, config and library give one answer from any
  directory; a repository's or rule set's entry is refused by file and line, as is a
  malformed one, without repeating a value. The program sees its arguments as written
  and only the variables it names. Both sides keep to the printed schemas, and the
  README's example is run from the README. A later run or rule set replaces an
  earlier one, an answer that contradicts itself is refused whole, an address it gives
  stands only where none can be built, its own counts are never taken, and refreshes
  that race share the answers. An index that cannot be written still answers and warns.
- **Discovery as a library** (`discovery_library.rs`): a program linking only
  `llmlint::discovery` (`discovery_library/notes.rs`) gets the same refresh, cursor,
  limits, kinds of failure and index for documents of its own, apart from llmlint's,
  and an entry it builds in code is refused as a written one is.

History beside released tools is `released/AGENTS.md`.

## Unit vs e2e

Pure domain logic (validation, planning, voting, schema, rendering, reporting)
and the oneharness client's process handling are unit-tested in-module. The
`#[cfg(unix)]` subprocess timeout/capture tests run on Linux/macOS; the coverage
threshold is therefore enforced on Linux CI.
