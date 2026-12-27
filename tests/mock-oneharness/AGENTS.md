# tests/mock-oneharness/AGENTS.md

The `llmlint-mock-oneharness` fixture: the deterministic oneharness wire double
the e2e journeys (and the screenshots, benchmarks and Windows color check) put
behind `--oneharness-bin`. It stands in for the one genuinely-external boundary
only; it never reimplements llmlint's own logic.

## Fixture control (env vars read by the mock)

- `config [--cwd DIR] [--config PATH]... --format json` answers like real
  `oneharness config`: the named files (else `$ONEHARNESS_CONFIG` under the
  nearest `oneharness.toml`/`.oneharness.toml` from `--cwd` up), each beneath its
  `extends` chain, then every `ONEHARNESS_<FIELD>` env override, as `{value,
  source}` leaves beside `config_files`, plus oneharness 0.35.0's plain-valued
  `domains` (each `[domains.NAME]` declaration, a later layer replacing it whole)
  and `domain_replacements` (with `domain` set, each `harnesses` entry with a
  variant whose `cleared_domains` names it, rewritten to `<harness>:<variant>`).
  An unreadable or invalid file exits 2. Reporting 0.38.2 or later
  (`LLMLINT_MOCK_VERSION`), it adds the plain `answer_settings`: a candidate per
  harness the selection reaches (`harnesses`, else `claude-code` and `codex` less
  `exclude` — real oneharness's registry is larger), with its effective `model`
  and answer-changing settings; the real-oneharness tier holds it to the release.
  It is what `llmlint fingerprint` queries; it never counts as a judge call.
  `LLMLINT_MOCK_CONFIG_REPLY=<text>` prints that text instead, to drive a
  malformed report.

- `LLMLINT_MOCK_VERDICTS=<path>` — JSON map `rule -> spec`; a spec is a bool
  (`holds`), an object (`{holds, violations}`, optionally `{relevant, rationale}`
  for a relevance-gated rule), or an array of specs (one per judge call).
- `LLMLINT_MOCK_STATE=<dir>` — per-rule call counter backing array specs; use
  `--max-parallel 1` so the sequence is deterministic.
- `LLMLINT_MOCK_DUMP=<file>` — record the rendered `--system` prompt, to assert
  which files/rules reached the judge (globbing + template render).
- `LLMLINT_MOCK_REPLIES=<file>` — a JSON array of `structured` values, one per
  `run` call in arrival order (the last repeating), emitted verbatim as a
  schema-valid reply: how a journey hands llmlint `{}` or a reply naming fewer
  (or other) rules than the call selected. A script that is set but unreadable,
  not a JSON array, or empty is refused (exit 2), never a silent default.
- `LLMLINT_MOCK_FAIL_SCHEMA` / `LLMLINT_MOCK_NO_STRUCTURED` / `LLMLINT_MOCK_GARBAGE`
  — force oneharness failure shapes.
- `LLMLINT_MOCK_PROMPTLOG=<dir>` — one JSON file per `run` call with the `system`
  prompt and user `prompt` it received, to assert every prompt's size and what it
  carried (`DUMP` keeps only the last).
- `LLMLINT_MOCK_TREELOG=<dir>` — one JSON file per `run` call with the rule
  names it was asked about (`rules`) and every file under its `--cwd` (`.git`
  aside) as `files: {path: contents}`, a symlink as `{"symlink": target}`: the
  working tree the judge could read (llmlint-test's journeys assert on it).
- `LLMLINT_MOCK_DUMP_ARGS=<file>` — record the raw `run` arg vector, to assert
  which flags llmlint passed (e.g. `--harness` omitted when an agent leaves it unset).
- `LLMLINT_MOCK_DUMP_HISTORY_LABELS=<dir>` — record the history-label environment
  seen by `--version` and `run` separately, to assert session-only label injection.
- `LLMLINT_MOCK_DUMP_SCHEMA=<file>` — copy the generated `--schema` JSON, to
  assert its shape (e.g. each rule's `name`/`rationale`/`holds` ordering).
- `LLMLINT_MOCK_RUNLOG=<dir>` — one file per invocation listing the rules it
  judged, to count oneharness calls and assert how rules were batched.
- `LLMLINT_MOCK_SPAWNLOG=<dir>` — one file per **process spawn** (the arg vector),
  written before any subcommand branching so it covers the `--version` pre-flight
  too. `RUNLOG`/`DUMP` only prove no *judge* ran; an empty spawn log proves the
  binary was never executed — what a guard that must cost nothing needs to show.
  Pair it with a resolving control invocation, so an empty log can't mean "never
  wired".
- `LLMLINT_MOCK_OBSERVED_MODEL=<name>` — the `observed_model` each result carries
  beside its `model` (the `--model` given), as a harness that names the model that
  answered does.
- `LLMLINT_MOCK_HISTORY=<dir>` — turn on a stand-in for oneharness's own history:
  each `run` leaves a session file under `<dir>/<project>/`, in the lines and the
  place the released oneharness writes, and names it as the report's `history_file`,
  and `history show <session> --project P --history-dir <dir>` reads it back. So
  what links `oneharness-core` reads these sessions too. `LLMLINT_MOCK_HISTORY_SEALED=1` leaves a file no record can
  be read from, as a session sealed for a confidentiality domain is. The released oneharness's own store is driven by
  `llmlint-e2e-released`.
- `LLMLINT_MOCK_BARRIER=<dir>` (+ `_N`, `_MS`) — a rendezvous that releases only
  when `N` invocations are present at once, to prove `--max-parallel` overlapped
  them (a serial wave times out instead).
