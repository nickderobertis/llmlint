# src/AGENTS.md — the llmlint crate

The published crate (lib + bin `llmlint`): its conventions and its architecture.
Its Nx project is rooted here (`src/project.json`) although the package is the
root `Cargo.toml`, so the project owns only what it compiles. User-facing
behavior is the README's; what follows is what the code and README do not make
obvious.

## How llmlint drives oneharness

One `oneharness run` per `(agent, judge, batch)`, plus at most one corrective
re-ask (`MAX_REWORKS`). Resolution of the binary lives in `Client::new`
(`src/io/oneharness.rs`); PATH always wins over the sibling fallback, so an
environment's chosen oneharness is never shadowed.

- **Judge, never editor:** every run passes `--mode read-only`. The rendered
  prompt goes by `--system-file`, never inline: a briefing that inlines every
  diff would hit the OS argv limit. `--format json` is always passed.
- The floor is **oneharness >= 0.14.0** (`oneharness::MIN_VERSION`). `lint` and
  `doctor` refuse an older or unparseable version with exit 2 before any run.
  Bump `MIN_VERSION`, the `oneharness-cli` floor in `pyproject.toml` and this
  statement together; unit tests hold them to each other.
- **A deferred tool is its own error:** `parse_verdicts` checks
  `failure_kind: "tool_deferred"` before the schema and no-structured branches,
  so a harness that defers tools (the judge must read code) gets
  `Error::ToolDeferred`, not an opaque schema failure.
- **Never trust `results[0]` in fallback mode:** it may be a harness skipped as
  unavailable. Read the harness `fallback.ran` names (`select_winner_index`); a
  chain with no success errors naming the whole chain.
- **Layered oneharness configs:** every resolved config is its own `--config`,
  lowest layer first (plugins and nested configs most distant first, then
  `LLMLINT_ONEHARNESS_CONFIG`, then `--oneharness-config`). More than one file
  needs `LAYERED_CONFIG_MIN_VERSION`; below it `lint` exits 2, never falling back
  to the first file. One file keeps the `MIN_VERSION` argv, which is why
  `pyproject.toml`'s floor stays at `MIN_VERSION`.

## Verdict invariants

- **A finding outside its scope can never redden the build.** A violation pinned
  to a file outside its rule's scope gets one re-ask with the exact per-file rule
  lists; if it survives, it is dropped, and a fail whose whole basis was out of
  scope becomes a pass (`applicability::clean_verdict`, pure).
- **A reply answers exactly its batch** (`hold_reply_to_batch`): an unselected
  rule name is dropped, an unanswered selected rule is an errored result, so exit 0
  means every selected rule has a verdict.
- **Line attribution is enforced post-vote**: an opted-in failing rule that still
  reports a violation without file and line is one batched exit-2 error
  (`domain::attribution`), never an imprecise pass-through.
- **A split rule is one judge's vote.** Prompt-size parts merge per judge index
  (`RuleVerdict::merge_parts`), never as extra votes. Parts are a pure function
  of file, rules, template and bound, so anything new that can change a split must
  reach `llmlint fingerprint`'s material.
- **Agents are the hard isolation boundary:** the planner never batches rules
  across agents, even when merging would save tokens.
- **Batching cost** is lexicographic: tokens billed, then per-rule exposure, then
  balance. `cost::Model::assign` is a proven minimum within its node budget and a
  heuristic past it; the `domain::cost` tests brute-force the optimum.
- The plan explanation is built while deciding, so it cannot drift; the human
  report does not re-render it.

## Ignore directives

- **One scan path.** Structure checks live in `src/domain/ignore.rs`, wired once in
  `commands/ignores.rs` for `lint`, `check-ignores` and `lint-config`; never
  reimplement the scan in a command. `--no-ignore-check` skips only that
  structural pre-flight, for pipelines that run it as its own step.
- **llmlint enforces suppression, not the prompt.** A whole-file directive drops
  the file from that rule's scope in the planner (a rule left with nothing is
  `Ignored`, distinct from `Skipped`); line and block directives drop violations
  post-vote. A custom template may omit the ignore guidance without changing
  behavior.
- Diff trimming (`domain::diffmodel`) replaces only whole change runs whose every
  added line is ignored for every applicable rule, never part of a run.

## Selecting files

- **Explicit `FILES` intersect each rule's globs**, and `exclude` wins even over a
  named file. An empty intersection skips the rule (reported), never errors.
- **A named file must be readable** (`files::unresolved` does `read_text`'s own
  read, so the two never disagree): a directory or absent path is exit 2 before
  any judge call, because a mistyped path would otherwise narrow the run silently
  into a false green. Under `--diff` an absent tracked path is allowed (a
  deletion), but only an *absent* one. A glob matching nothing is deliberately
  not an error: its narrowing is already reported in the summary, `-v` and the
  plan, and a warning would fire on every legitimate empty match. Pinned by
  `a_config_glob_that_matches_nothing_is_reported_not_rejected`.
- **`--diff`** restricts targets once, at the I/O boundary (`restrict_to_changed`),
  before the ignore scan and planning. `diff::provider()` is the only place a
  backend maps to an impl. An explicit base is trusted as-is (a bad ref is git's
  exit-2 error). A `--diff git` run outside a work tree is exit 2.
- **Hook-proof git spawns.** Git's repository environment variables outrank `-C`,
  and a hook exports `GIT_DIR`, so an inherited environment would judge the hook's
  repository and pass clean. Every git spawn goes through `diff::git_command`,
  which clears `AMBIENT_REPOSITORY_VARS`; add no bare `Command::new(git_bin)`,
  tests included.

## Settings and discovery

- **Precedence: CLI > `LLMLINT_` env > config > default.** `io::env::ENV_SETTINGS`
  is tested against `SETTING_KEYS`, so add a new session setting's variable there.
  A malformed value is an exit-2 `Error::Env` naming the variable. `files.include`
  replaces by layer; `files.exclude` accumulates across layers, so a per-run
  exclude never drops a config's safety exclude. `LLMLINT_NO_HISTORY` is honored
  only when `LLMLINT_HISTORY_ENABLED` is unset.
- **Discovery is nested.** Up from `cwd`, every config merges, nearest wins.
  Down, each subtree config scopes its rules to its own directory. Session settings
  come from `cwd` and up only: a leaf scopes rules, never the run. A subtree agent
  may serve only rules under its own directory (`load_discovered` exits 2
  otherwise), so a nested folder cannot retune how an outside rule is judged.
  With explicit `FILES`, only subtrees holding a passed file load.
- **`history.discovery` is read from the config in the home directory and no other**,
  wherever a command runs (`configfs::user_level_discovery`), and `load_node` refuses
  it anywhere else.
- **Each discovered config walks its own include chain.** The visited set is per
  config, so a plugin several subtrees include folds into each, and its rules are
  one declaration rooted at every one (`Loaded::scopes` holds a list; resolve
  through `ignores::scopes_of`/`resolve_rule_files`, never one scope). A rule is
  keyed by its declaring file, so the same name from two files is still a
  duplicate. Each file is read, fetched and recorded in provenance once.
- **The plugin cache is keyed by the version a fetched document declares, never by
  the pin** (a pin is a range; keying by it freezes a host on its first fetch).
  `CacheMeta`, `CACHE_SCHEMA` and the golden in `tests/fixtures/plugin_cache/`
  move together. Entries revalidate after `LLMLINT_PLUGIN_TTL` (default 3600
  seconds); a revalidation that fails reuses the entry and never fails the run, so
  it is one request. Only a download with no entry behind it is tried again, within
  `DOWNLOAD_LIMITS`, which counts the time really waited: a sleep overshoots, and
  `llmlint-plugin-outage-wait-seconds` holds the sum to the same 30 seconds.

## Contracts

- **`{{ }}`, `string` and `join` write `true`, `false` and `none`** whatever minijinja
  writes (`domain::jinja`), by its public interface alone, never `unstable_machinery`.
  Anything else a newer minijinja renders another way is taken, and stated in README.md.
- **`src/domain/` is pure**; all process, filesystem and env I/O is in `src/io/`.
  Never hide I/O in a helper that looks pure.
- **`llmlint fingerprint`** is the Nx `runtime` input of five repositories' cached
  judged lint: one line of 64 lowercase hex, exit 0, nothing on stdout on failure.
  It resolves through `lint`'s own code and asks oneharness for its resolved
  configuration, never re-implementing oneharness's resolution. It hashes
  effective values without sources, paths or `RECORDING_ONLY` settings (manager
  ruling: history settings only record a run). Anything new that can change a
  verdict must reach its material, or a cache replays a stale verdict.
- **`src/history/documents.rs`** declares every document rules, runs and rule
  history are written in; its head states what holds for all of them. A shape
  llmlint-test declares too (`Source`, `Discovery`, `Outcome`, …) must change in
  both crates at once: a llmlint-test journey compares the two built schemas,
  descriptions included. After a change, regenerate the goldens
  (`tests/fixtures/document_schemas/`), then both SDKs
  (`sdks/AGENTS.md` has the commands), and bring the examples
  (`tests/fixtures/history_documents/`, whose README tells their one story) along.
- **llmlint holds nothing about testing rules**: a command, flag, setting,
  document or SDK function for that belongs to llmlint-test, and
  `tests/release-targets/ownership.rs` fails on one here.
- **`validate`** routes each static check through the function its standalone
  command uses, so the two never disagree. `check-version-bump` with a versioned
  config and no repository is exit 2, never a silent pass.
- **History** writes are best-effort: a failure is a stderr warning, never a
  different exit code, and stdout stays the report channel. It is recorded before
  the report is printed, which names it (`history_id`).
- **Every question reads history through one seam**, `history::origin::Origin`,
  which knows nothing of files: `history::answer` builds each document over it, and
  `io::history::local` is this machine's. Another place history can come from is
  another `Origin`; `history::everywhere` joins them. A question is a method of
  `history::History`, and the command line only parses flags for it and prints, so
  the two cannot answer differently; a filter or question added to one is added to
  both.
- **`discovery` names nothing of llmlint's history**: another tool links it for its
  own documents, so what is about runs and rules stays in `src/history/`
  (`discovered`, `everywhere`), and which plugins are registered in
  `io::history::registered`. Its envelope types are re-exported by
  `history::documents`, whose schemas they are part of.
- **A discovery plugin's program starts only in `io::discovery::program`**, from a
  refresh or for the text of one diff or conversation. It gets a cleared environment
  and the user's home as its directory, never the caller's, which may be somebody
  else's repository. What it says is data: `history::discovered` renames what only its
  own machine has (`local:` files, older run ids) before anything else sees it, and
  drops addresses no browser should be sent to. No error over an entry repeats more
  than its name, since a value can stand where a variable's name goes; that is why
  entries are read by hand and a config holding any is reported without its lines.
- **What starts programs of its own** (`io::onevcs`, `llmlint-ui`) does so through
  `discovery::ProgramTree`, and calls `discovery::end_running` where it handles its own
  signals: one way of ending a program with everything it started.
- **An index of a plugin is deleted only for the user-level config**: a list by flag,
  environment or library is for one call. `registered.json` holds what that config last
  named.
- **The store's layout is private to `io::history::store`**, whose head describes
  it. An older llmlint shares the directory and deletes the `*.json` directly in
  it, so nothing of ours goes there. A run exists once its record does; the index
  is a cache that any read may rebuild. A change an older llmlint would misread
  raises `FORM`, which makes that llmlint refuse and name the version to use.
- **A rule is its declaring file and its name** (`history::identity`): the hosted
  repository's file, whether read from a checkout or from an address naming that
  repository. Changing how an id is made splits every rule's history in two.
- **Links and transcripts are other programs' answers**: `onevcs link` once per
  answer, oneharness's own store once per transcript. Neither can fail an answer. Run labels' grammar
  lives only in `domain::labels` and their contract is the README's "Labelling
  runs", which onejudge parses. The record is pinned by
  `tests/fixtures/history_record/`; change its shape, bump
  `RECORD_SCHEMA_VERSION` and move the goldens in one commit. The e2e harness
  points `LLMLINT_HISTORY_DIR` at a temp dir.
