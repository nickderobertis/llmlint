//! `llmlint check-ignores`: validate the *structure* of inline `llmlint: ignore`
//! directives in the target files — fast, deterministic, and free of any model
//! or oneharness call. It is the same pre-flight `lint` runs, lifted into its own
//! command so it can sit in the tight static-check loop next to fmt/clippy and
//! catch a typo'd or reason-less ignore long before a (paid) judge run.

use crate::cli::CheckIgnoresArgs;
use crate::commands::ignores;
use crate::domain::config::validate;
use crate::domain::ignore::UnknownRules;
use crate::errors::{Error, Result};
use crate::io::{configfs, files};

pub fn run(args: CheckIgnoresArgs) -> Result<i32> {
    let cwd = match &args.cwd {
        Some(d) => d.clone(),
        None => std::env::current_dir().map_err(|e| Error::Io(e.to_string()))?,
    };

    // Explicit CLI files relevance-gate the subtree cascade exactly as `lint`
    // does, so the two never disagree about which files are in scope.
    let loaded = configfs::load_with_targets(&args.config, &cwd, &args.files)?;
    let scopes = loaded.scopes;
    let plugins = loaded.plugins;
    let config = loaded.config;
    validate(&config)?;

    let cli_files = files::from_cli(&cwd, &args.files);
    // A passed path llmlint can't read is a usage error, the same one `lint`
    // raises: CLI files intersect the configured globs, so a mistyped path (or a
    // *ref* mistaken for one) would otherwise fall out of every rule's set and the
    // command would report a clean scan of files the caller never named.
    ignores::reject_unresolved(files::unresolved(&cwd, &cli_files))?;
    let targets = ignores::target_files(&cwd, &config, &scopes, &cli_files)?;
    let known = ignores::known_rules(&config);

    // A malformed directive is a hard exit-2 error (`Error::IgnoreDirective`),
    // exactly as it is for a lint run; a clean scan is quiet but for one line so
    // the command is usable in a noisy pre-commit loop.
    ignores::check(&cwd, &targets, &known, &plugins, UnknownRules::Error)?;
    println!(
        "llmlint: ignore directives OK ({} file(s) scanned)",
        targets.len()
    );
    Ok(0)
}
