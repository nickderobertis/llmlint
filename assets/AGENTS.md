# assets/AGENTS.md — the config-lint-plugin project

The published contract directory: `config_lint.yml` (llmlint's own versioned
plugin, which consumers pin `@1` and fetch from `main` by path),
`llmlint.schema.json` (the config schema consumers reference from `main`,
generated from the crate's types and held to them by the
`committed_asset_matches_generated_schema` unit test), and the default and init
templates the binary embeds. Never move or rename a file here: the paths are
published. A contract project: it depends on nothing, and the `llmlint` crate
depends on it.

- **Version bumps.** A change to `config_lint.yml` without a `version:` bump
  silently changes behavior under consumers' fixed pin; `just check-version-bump`
  catches it (out of `check`, since it needs a base ref; CI runs it against the PR
  base). Bump the plugin's `version` and the `@1` pins (`init.llmlint.yml`,
  README, `CONFIG_LINT` in the e2e suite) together when its checks change
  incompatibly.
- **config-lint is llmlint's own dogfood**: its rules lint llmlint config files
  themselves — the README's "Writing good rules" guidance, enforced. It is the
  *complement* of the structural checks: unique names, valid identifiers and
  resolvable agents stay deterministic in `validate` and are deliberately not
  re-checked here. Each rule is phrased to pass its own checks.
  - Every rule sets `require_line_attribution: true`, so a finding always cites
    the offending rule's file and line.
  - The rules run on the **default agent**, not a dedicated one: batching is
    per-agent, so a dedicated agent would double a small consumer's model usage;
    on the default agent they batch with the consumer's own rules into one call.
  - Each rule scopes itself to config files with its own `files` filter (shared
    via a `&config_files` YAML anchor; there is no `agent.files`), so the plugin
    always lints configuration, not source.
  - Two entry points, one rule set: consumers include it as a plugin (the
    `CONFIG_LINT_URL`, on by default in `llmlint init`, resolved offline from the
    embedded copy via `assets::bundled_url` — no network, cache or pin bump), or
    run `llmlint lint-config` (`commands/lint_config.rs`: the `lint` engine with
    this config force-loaded by `configfs::load_config_lint`, no discovery, the
    ignore-directive check first, then `lint::run_loaded`).
