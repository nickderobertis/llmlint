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
`src/commands/fingerprint.rs` holds llmlint's report reader to all three. Add a
release's report here when its shape changes.
