# `oneharness config` reports

Each `<version>.json` is `oneharness config --cwd <dir> --format json` exactly as
that released `oneharness-cli` printed it (the command `Client::resolved_config`
runs), for one judge directory `<dir>` = `/tmp/ohcmp/judge`, with `HOME` at an
empty directory and no `ONEHARNESS_*` variable set:

- `oneharness.toml`: `extends = "harness/base.toml"`, `mode = "read-only"`,
  `harnesses = ["claude-code", "codex"]`
- `harness/base.toml`: `model = "base-model"`

`0.18.0` is the multi-file floor, `0.38.0` the last release before
`answer_settings`, and `0.38.2` the first with it (a new top-level plain object,
the report's `schema_version` left at `0.20`).
`every_released_report_within_the_floor_resolves_the_same_judge` in
`src/commands/fingerprint.rs` holds llmlint's report reader to all three, and
fails if one carries an entry `io::oneharness` does not classify
(`KNOWN_SETTINGS`, the metadata, the domain entries, `answer_settings`); an
unclassified entry is still read at runtime (as a plain entry or a setting by
its shape), so capturing a newer release here is how a new field gets a class.
`an_entry_llmlint_does_not_know_is_read_and_hashed_as_reported` extends the
0.38.2 report with entries no release has reported.
