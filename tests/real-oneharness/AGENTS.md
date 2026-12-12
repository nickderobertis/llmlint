# tests/real-oneharness/AGENTS.md

<!-- llmlint: ignore-block[agents_md_durable_and_terse] the tier's journey list is the only reference for what this out-of-gate tier proves, since no gate run shows it, so it is kept complete rather than terse -->
## Real-oneharness tier (`real_oneharness.rs`)

The hermetic suite doubles oneharness, so it can prove which `--config` files
llmlint forwards and in what order, but not that a later file's settings win.
`just test-oneharness` closes that gap without a model: it installs the released
`oneharness-cli` at the justfile's `oneharness-cli-version` pin — the multi-file
floor, `LAYERED_CONFIG_MIN_VERSION` — runs the real `llmlint` against the mock
(which records the argv), and hands the recorded `--config` list, verbatim and
from the same working directory, to the real `oneharness config --format json`.
Each journey asserts the forwarded list, that oneharness loaded exactly those
files, and that the resolved `mode` is the highest layer's, attributed to it:
the later of two configured files; a repository config over its plugin's; the
nearest of nested llmlint configs (with a path configured at both levels);
`LLMLINT_ONEHARNESS_CONFIG` over the config files; and a `--oneharness-config`
flag over both. `fingerprint_reads_the_real_harness_configuration` holds `llmlint
fingerprint` to the real `oneharness config` report (the shape the hermetic
double assumes): one digest across two checkouts, a new one when the model moves
in a discovered or named file's `extends` parent or through `ONEHARNESS_MODEL`,
and none for the recording-only history labels.
`the_mock_reports_the_real_domain_entries` is the drift gate for the report's
confidentiality-domain entries: for one sealed config (two declared domains, two
cleared-variant replacements) the mock's `domains` and `domain_replacements` must
equal the released binary's, and the fingerprint must admit that report and move
with a domain's field or a replacement's variant.
`the_mock_reports_the_real_answer_settings` is the same gate for
`answer_settings`, over a two-candidate chain and each edit below; and
`the_judgment_digest_follows_only_the_real_answer_settings` holds `fingerprint
--judgment` to the released report: one digest across routing-only edits (an
added `unset_env`, a changed `billing`, an unreached variant, a reordered chain),
a new one for a reachable candidate's `model`, `mode`, `allowed_tools`, `args` or
reasoning effort. Report journeys point `HOME` at an empty directory so the
host's own oneharness user config never joins the files they lay out. The report journeys run a second
pin, `oneharness-cli-report-version` (the release whose report the mock
reproduces, passed as `LLMLINT_REAL_ONEHARNESS_REPORT`), since the floor predates
the domain entries and `answer_settings`; raise it when the mock follows a newer report. The tests are `#[ignore]`-d; run without the recipe's
`LLMLINT_REAL_ONEHARNESS` they fail rather than skip. Two run in every gate
(this project's `test`): `the_tier_pins_the_multi_file_floor` holds the pin to
the constant, and `fingerprint_reads_the_report_release_in_the_gate` runs the
built `llmlint fingerprint` (and `--judgment`) against the report pin, which
`just bootstrap` installs under `.dev/`, so a report a fresh install resolves
cannot break every lint unseen (0.38.2's `answer_settings` once did).
<!-- llmlint: ignore-end[agents_md_durable_and_terse] -->

`install-oneharness.sh` also installs a third pin, `llmlint-test-oneharness-version`
(read from `llmlint-test/oneharness-version`), which `just bootstrap` installs for
llmlint-test's judge-report reconciliation (`llmlint-test/AGENTS.md`).

## Running

`just test-oneharness` runs this project's `network` target (`network.sh`).
Free and model-free but networked, so it is outside the gate tiers; the two
non-ignored tests above are this project's `test` target, in them (it builds
llmlint first, and needs `just bootstrap`'s report-pin install).
