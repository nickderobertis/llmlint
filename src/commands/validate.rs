//! `llmlint validate`: run every deterministic, model-free check in one pass —
//! the fast static gate for an llmlint project. It chains, cheapest first:
//!
//! 1. **Config structure** — load the discovered (or explicit `--config`) config
//!    and run the same structural validation a lint does (unique rule names, valid
//!    identifiers, resolvable agents). A bad config is a hard exit-2 error.
//! 2. **Ignore directives** — the deterministic `check-ignores` structure check
//!    over the target files.
//! 3. **Version bumps** — the deterministic `check-version-bump` check: a versioned
//!    config that changed vs the base must bump its `version`.
//!
//! Every step is free of any model/oneharness call, so `validate` sits in the tight
//! static loop next to fmt/clippy — the one command that runs all of llmlint's own
//! deterministic checks together. The LLM-as-judge passes stay in `lint` /
//! `lint-config`. Each check also has a standalone command (`check-ignores`,
//! `check-version-bump`); `validate` routes through the *same* shared functions, so
//! it can never disagree with running them one by one.

use crate::cli::ValidateArgs;
use crate::commands::{ignores, lint, version_bump};
use crate::domain::config::validate;
use crate::domain::ignore::UnknownRules;
use crate::errors::Result;
use crate::io::{configfs, env};

pub fn run(args: ValidateArgs) -> Result<i32> {
    let cwd = lint::resolve_cwd(&args.cwd)?;

    // 1. Config structure. This also yields the target files (and their subtree
    // scopes) for step 2, so the ignore scan sees exactly what a lint run would.
    let loaded = configfs::load(&args.config, &cwd)?;
    let mut config = loaded.config;
    let mut scopes = loaded.scopes;
    let plugins = loaded.plugins;
    // Fold the `LLMLINT_*` env overrides in as part of the static gate: a
    // malformed env value (a non-numeric timeout, a bad bool) is a boundary
    // error caught here alongside the config-structure checks.
    let pre_files = config.files.clone();
    env::apply_overrides(&mut config)?;
    // `--exclude` layers onto the session `files.exclude` denylist so the
    // ignore-directive scan (step 2) sees the same target set a `lint` with the
    // same `--exclude` would — CLI wins over config, on top of the env layer.
    config.files.exclude.extend(args.exclude.iter().cloned());
    // Re-point session-level rule scopes at the overridden filter (see `lint`), so
    // an env/CLI `files` override narrows the ignore scan the same way it narrows a
    // lint run.
    if config.files != pre_files {
        ignores::retarget_session_scopes(&mut scopes, &cwd, &config.files);
    }
    validate(&config)?;

    // 2. Ignore-directive structure over every target file (no CLI narrowing:
    // `validate` is a whole-project gate).
    let targets = ignores::target_files(&cwd, &config, &scopes, &[])?;
    let known = ignores::known_rules(&config);
    ignores::check(&cwd, &targets, &known, &plugins, UnknownRules::Error)?;

    // 3. Version bumps for the discovered versioned config files (an empty CLI file
    // list makes `check` default to the discovered llmlint configs; it touches git
    // only if any of them declares a `version`).
    let backend = args.diff.unwrap_or_default();
    let versioned = version_bump::check(&cwd, &[], backend, args.diff_base.clone())?;

    println!(
        "llmlint: static checks passed ({} file(s) scanned for ignores, \
         {versioned} versioned config(s) checked)",
        targets.len()
    );
    Ok(0)
}
