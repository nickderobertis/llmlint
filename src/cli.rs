//! Command-line interface (clap). `lint` is the default when no subcommand is
//! given, so `llmlint [FILES...]` works like any other linter.

use std::path::PathBuf;

use clap::builder::TypedValueParser;
use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::domain::labels::{self, Label};
use crate::history::documents::{
    DiscoveredBy, DocumentName, Outcome, PageCursor, PruneMode, RepositoryId, RunId, SessionId,
    SourceId,
};
use crate::history::query::{EvaluationSort, Moment, RuleSelector, RuleSort, RunSelector, RunSort};
use crate::io::diff::DiffBackend;
use crate::io::history::RecordingRequest;

#[derive(Parser, Debug)]
#[command(
    name = "llmlint",
    version,
    about = "LLM-as-judge linter for checks deterministic linters can't express.",
    args_conflicts_with_subcommands = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Default (no subcommand): run the lint.
    #[command(flatten)]
    pub lint: LintArgs,
}

#[derive(Subcommand, Debug)]
// `LintArgs` is the largest variant by design (it carries every lint flag) and
// `Cli` flattens the same struct for the default path, so boxing it here would
// just add indirection to a value parsed once at startup — and clap's derive
// doesn't flatten through a `Box`. The size gap is harmless for a short-lived
// CLI enum.
#[allow(clippy::large_enum_variant)]
pub enum Command {
    /// Run the LLM-as-judge lint (this is the default).
    Lint(LintArgs),
    /// Lint llmlint config files with the bundled config-lint rules. This is the
    /// `lint` command with the bundled config-lint plugin included by default, so
    /// you don't have to add it to your own config: it first runs the
    /// deterministic ignore-directive (comment) check, then judges each config's
    /// rules for clear, unambiguous names and descriptions. Targets the discovered
    /// llmlint config files unless FILES are given.
    #[command(name = "lint-config")]
    LintConfig(LintConfigArgs),
    /// Validate inline `llmlint: ignore` directives (deterministic, no model
    /// call). Runs as part of `lint`; split out so it can sit in the fast
    /// static-check loop next to fmt/clippy.
    #[command(name = "check-ignores")]
    CheckIgnores(CheckIgnoresArgs),
    /// Check that every versioned config file changed vs a base also bumped its
    /// top-level `version:` (deterministic, no model call). A config that declares
    /// a `version:` is a published plugin consumers pin with `@`; changing it
    /// without a bump silently alters behavior under a fixed pin. Targets the
    /// discovered llmlint config files, or the FILES you name (e.g. an oddly-named
    /// plugin config). Compares against `HEAD` unless `--diff-base` is given.
    #[command(name = "check-version-bump")]
    CheckVersionBump(CheckVersionBumpArgs),
    /// Run every deterministic, model-free check in one pass: config structure,
    /// `llmlint: ignore` directives, and version bumps. The fast static gate for a
    /// project — chains the standalone checks (`check-ignores`,
    /// `check-version-bump`) through the same code, so it never disagrees with
    /// running them one by one. The LLM-as-judge passes stay in `lint`.
    Validate(ValidateArgs),
    /// Write a starter llmlint config file.
    Init(InitArgs),
    /// Print the effective merged config as JSON (add `--sources` to trace where
    /// each rule, agent, and setting is defined).
    Config(ConfigArgs),
    /// Show which file (or plugin URL) a config item comes from — the place to
    /// edit it. Pass a path like `oneharness.model`, `agents.<name>`,
    /// `rules.<name>`, or `rules.<name>.<field>`; prints the source and nothing
    /// else, for scripting. The broad view is `config --sources`.
    Where(WhereArgs),
    /// Print the rules that would judge the given paths — before anything is
    /// written. `--files` takes paths that need not exist, matched as `lint`
    /// matches named files (config `files`, `--exclude`, each rule's own `files`,
    /// nested configs and plugins resolved as `lint` resolves them); `--diff`
    /// takes the changed paths `lint --diff` would judge. Each matched rule is
    /// listed with its description and judging agent, and each of those agents
    /// once with its framing; a rule switched off with `relevance: false` never
    /// appears. Starts no harness and makes no model call.
    Rules(RulesArgs),
    /// Check that oneharness is installed and reachable. With `--probe`, also
    /// make a real (billed) harness call that confirms the harness *executes*
    /// tools inline rather than deferring them to a controller — the
    /// bridged/managed-session trap where llmlint's judge silently dead-ends.
    Doctor(DoctorArgs),
    /// Inspect logged run results. With no id, list recent runs; with an id (or
    /// `latest`), show that run's full results — the complete per-rule detail the
    /// terminal report omits. Drill in with `--status`/`--rule` filters, narrow to
    /// labelled runs with `--label KEY=VALUE`, print the record's path with
    /// `--path`, or emit `--format json`.
    ///
    /// The subcommands ask about all runs at once: what each repository, rule and
    /// run came to, the diff and the conversation behind a verdict, and how much
    /// space it all takes. Each prints its document of `llmlint schema` with
    /// `--format json`, and covers the last 90 days unless given dates.
    History(HistoryArgs),
    /// Report the on-disk plugin cache: per cached plugin, its URL, its version
    /// pin, the version it resolved to, when the origin last confirmed it, and
    /// whether a newer version satisfying that pin is already known. A pin is a
    /// *range*, so a long-lived cache can hold an older version than the pin
    /// promises — this is where to look when a rule a plugin declares seems not
    /// to exist. `llmlint plugins clear` empties the cache so the next run
    /// refetches. Deterministic: no model, oneharness, or network call.
    Plugins(PluginsArgs),
    /// Print the JSON Schema (2020-12) of one of the documents llmlint's rules,
    /// runs and rule history are written in, or with no NAME one schema holding
    /// every document. What an SDK is generated from, and what a discovery plugin
    /// (a program that supplies history from somewhere else) is written against.
    /// Reads no config and makes no model call.
    Schema(SchemaArgs),
    /// Print one stable SHA-256 digest of everything that decides a `lint`
    /// verdict, as exactly one line of 64 lowercase hex characters — the cache
    /// key for a judged-lint result (e.g. an Nx `runtime` input), so a verdict is
    /// replayed only for the judge that produced it. Run with the same options
    /// and environment as a `lint` invocation, it describes the judge that
    /// invocation would run, and makes no model call.
    ///
    /// The digest covers llmlint's own version; the effective merged
    /// configuration, every remote plugin as the version actually fetched (so a
    /// range pin like `@1` resolving to a newer version changes it); the prompt
    /// template in force; and the oneharness configuration the judge would run
    /// under — the files `oneharness.config` and `--oneharness-config` name, or
    /// oneharness's own discovered configuration, every `extends` parent, and the
    /// `ONEHARNESS_*` environment overrides, as `oneharness config` resolves them,
    /// its confidentiality-domain declarations and chain replacements included
    /// — with the version the oneharness binary reports.
    ///
    /// It holds nothing checkout-specific: paths inside the lint directory are
    /// taken relative to it, and the oneharness binary's path,
    /// `LLMLINT_ONEHARNESS_BIN`, `HOME`, and the plugin cache's location and
    /// confirmation times contribute nothing, so the same judge in two worktrees
    /// prints the same digest. Recording-only settings, which cannot change a
    /// verdict, are left out too: llmlint's `history.enabled`,
    /// `history.max_runs`, `history.diffs`, `history.dir` and `history.discovery` (and
    /// `LLMLINT_HISTORY_*`,
    /// `LLMLINT_NO_HISTORY`), and oneharness's `history`, `history_dir`,
    /// `history_pointer_file` and `history_labels`.
    ///
    /// On failure (a config that does not parse or validate, a plugin that
    /// cannot be resolved, a harness configuration that cannot be read or
    /// resolved, a oneharness that cannot report its version) it prints nothing
    /// on stdout, names the cause on stderr, and exits non-zero.
    Fingerprint(FingerprintArgs),
}

#[derive(Args, Debug, Default)]
pub struct LintArgs {
    /// Files to lint. When given, they are **intersected** with the file globs
    /// (the config's, and any per-rule `files`): a rule judges a file only when
    /// its own globs match it too, and a rule left with none is skipped for this
    /// run. `--exclude` stays a denylist that wins over both. A path llmlint
    /// can't read as a file (absent, or a directory) is an error, not a smaller
    /// run (under `--diff`, a path deleted from the work tree is still accepted).
    pub files: Vec<PathBuf>,

    /// Glob(s) to exclude from the target files; repeatable. Adds to the config's
    /// `files.exclude` — a cwd-rooted denylist that always wins (it narrows the
    /// selected set and can never re-include a path).
    #[arg(long = "exclude", value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// llmlint config file(s); repeatable. Replaces nested upward discovery.
    #[arg(long = "config", short = 'c', value_name = "PATH")]
    pub config: Vec<PathBuf>,

    /// oneharness config file to forward via `--config` (repeatable; layered
    /// above the configured ones, later flags overriding earlier).
    #[arg(long = "oneharness-config", value_name = "PATH")]
    pub oneharness_config: Vec<PathBuf>,

    /// Override the oneharness binary (else `$LLMLINT_ONEHARNESS_BIN`, PATH, or
    /// a `oneharness` beside the llmlint executable).
    #[arg(long = "oneharness-bin", value_name = "PATH")]
    pub oneharness_bin: Option<String>,

    /// Override the master prompt template with this file's contents (wins over
    /// the config's `prompt_template`).
    #[arg(long = "prompt-template", value_name = "PATH")]
    pub prompt_template: Option<PathBuf>,

    /// Default judge model, forwarded to oneharness (overrides config
    /// `oneharness.model`; a per-agent `model` still wins for that agent).
    #[arg(long = "model", value_name = "NAME")]
    pub model: Option<String>,

    /// Schema-validation re-prompt budget (oneharness `--schema-max-retries`;
    /// overrides config `oneharness.schema_max_retries`).
    #[arg(long = "schema-max-retries", value_name = "N")]
    pub schema_max_retries: Option<u32>,

    /// Require a `rationale` for every rule's verdict (the default). Overrides
    /// the config's `rationales`; a per-rule `rationale` still wins. Use
    /// `--no-rationales` to turn rationales off.
    #[arg(long = "rationales", overrides_with = "no_rationales", action = clap::ArgAction::SetTrue)]
    pub rationales: bool,

    /// Disable rationales for this run (overrides config; a per-rule `rationale`
    /// still wins). The inverse of `--rationales`.
    #[arg(long = "no-rationales", overrides_with = "rationales", action = clap::ArgAction::SetTrue)]
    pub no_rationales: bool,

    /// The most characters any one judge prompt may hold (overrides config
    /// `max_prompt_chars`; default 1,000,000, under codex's 1,048,576-character
    /// turn limit). A batch whose prompt — template, rules, files and their diffs
    /// — would exceed it is split across more judge calls, every rule still
    /// judging each of its files exactly once (`--plan-only` shows the split). A
    /// single file whose own prompt is over it is an errored result naming the
    /// file, its prompt size and the bound, and is never sent.
    #[arg(long = "max-prompt-chars", value_name = "N")]
    pub max_prompt_chars: Option<std::num::NonZeroU64>,

    /// Only run rules assigned to this agent (`default` for unassigned rules).
    #[arg(long = "agent", value_name = "NAME")]
    pub agent: Option<String>,

    /// Only run these named rules; repeatable.
    #[arg(long = "rule", value_name = "NAME")]
    pub rule: Vec<String>,

    /// Output format.
    #[arg(long = "format", value_enum, default_value_t = OutputFormat::Human)]
    pub format: OutputFormat,

    /// When to colorize the human report: `auto` (default) colors only when
    /// stdout is a terminal and `NO_COLOR` is unset, `always` forces color
    /// (e.g. through a pager or for a screenshot), `never` disables it. Has no
    /// effect on `--format json`.
    #[arg(long = "color", value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,

    /// When to draw the live progress view (rules resolving as judges return) on
    /// stderr: `auto` (default) shows it only for an interactive human — a
    /// terminal, not CI, not an AI agent; `always` forces the decision on (a pipe
    /// is still never animated); `never` disables it. The report on stdout is
    /// unaffected, as is `--format json`.
    #[arg(long = "progress", value_enum, default_value_t = ProgressChoice::Auto)]
    pub progress: ProgressChoice,

    /// Increase output detail. By default, failing rules (with their locations)
    /// and the summary line are shown. `-v` additionally itemizes every passed
    /// and skipped rule, and prints the oneharness debug view (exact command +
    /// result) to stderr. Ignored for `--format json`.
    #[arg(long = "verbose", short = 'v', action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Maximum judges to run in parallel.
    #[arg(long = "max-parallel", value_name = "N")]
    pub max_parallel: Option<usize>,

    /// Per-judge timeout in seconds (default 600).
    #[arg(long = "timeout", value_name = "SECS")]
    pub timeout: Option<u64>,

    /// Directory to lint from (config discovery + the harness cwd). Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,

    /// Review only the changed files, with each one's diff added to the judge
    /// prompt so it focuses on the changed lines. The target set becomes the
    /// intersection of the changed files with your configured globs (and any
    /// explicit FILES): a file with an empty diff vs the base is skipped with no
    /// model call, so an empty intersection is a clean exit 0. Bare `--diff` uses
    /// the `git` backend (compared against `HEAD`); pass a backend (`--diff git`)
    /// to choose one explicitly. Omitted: every file matching your globs is
    /// reviewed whole, as before.
    #[arg(
        long = "diff",
        value_name = "BACKEND",
        num_args = 0..=1,
        default_missing_value = "git",
    )]
    pub diff: Option<DiffBackend>,

    /// Base the `--diff` git backend compares target files against, instead of
    /// the default `HEAD`. Accepts any git revision — a branch, tag, commit, or
    /// an `A..B`/`A...B` range — so `--diff-base main` reviews exactly what the
    /// current branch changed versus `main` (skipping every file `main` didn't
    /// touch). A plain ref uses three-dot / merge-base semantics (like a PR's
    /// "Files changed"): the diff is taken from where the branch diverged, so
    /// commits that landed on the base branch after the fork aren't reported as
    /// this branch's changes. An explicit `A..B` range is passed to git as-is.
    /// Overrides the config `diff_base`. Requires `--diff`.
    #[arg(long = "diff-base", value_name = "REF", requires = "diff")]
    pub diff_base: Option<String>,

    #[command(flatten)]
    pub recording: RecordingArgs,

    /// Attach a caller-supplied label to this run's history record; repeatable.
    /// Split on the first `=`: KEY is 1-64 ASCII letters, digits, `.`, `_`, or
    /// `-`, beginning with a letter or digit; VALUE is 1-256 characters with no
    /// control characters. A repeated key takes the later value, and a `--label`
    /// overrides the same key from `LLMLINT_LABELS` (comma-separated `KEY=VALUE`
    /// entries). Find the run again with `llmlint history --label KEY=VALUE`. An
    /// invalid label is a usage error (exit 2) before any rule is judged.
    #[arg(long = "label", value_name = "KEY=VALUE")]
    pub label: Vec<String>,

    /// Print how the judge runs would be batched (agents, batches, and files
    /// dropped as ignored) and exit, without calling any harness or model. A
    /// zero-cost way to understand and debug the batching before spending judge
    /// calls.
    #[arg(long = "plan-only", action = clap::ArgAction::SetTrue)]
    pub plan_only: bool,

    /// Skip the deterministic `llmlint: ignore` **structure** check (the same one
    /// `check-ignores`/`validate` run), going straight to the judge. Well-formed
    /// directives are still honored — only the up-front structural validation is
    /// skipped. For a pipeline that already runs `validate` (with its own
    /// excludes) as a separate step, so the judge pass needn't re-check — and can
    /// therefore review files that legitimately contain *example* directives
    /// without tripping on them.
    #[arg(long = "no-ignore-check", action = clap::ArgAction::SetTrue)]
    pub no_ignore_check: bool,

    /// What to do with an inline ignore directive naming a rule no loaded
    /// config declares: `error` (the default) refuses the run (exit 2), so a
    /// typo never silently ignores nothing; `warn` goes on, the directive
    /// suppressing nothing, and lists it in the JSON report's `warnings` array
    /// (`{"kind": "unknown-rule-ignore", "path", "line", "rule"}`) and, for the
    /// human report, on stderr. For judging code written under other rules,
    /// such as an old commit. Overrides `LLMLINT_UNKNOWN_RULE_IGNORES` and the
    /// config `unknown_rule_ignores`.
    #[arg(long = "unknown-rule-ignores", value_name = "MODE", value_parser = str::parse::<crate::domain::ignore::UnknownRules>)]
    pub unknown_rule_ignores: Option<crate::domain::ignore::UnknownRules>,
}

/// How a run is kept in history: the options `lint` and `lint-config` share, each
/// above its `LLMLINT_HISTORY_*` variable and its `history` setting.
// llmlint: ignore-block[invalid_states_unrepresentable] clap gives each of two opposite flags a field of its own, as `--rationales` has; `overrides_with` keeps clap from setting both, and `chosen` makes the one choice before anything else reads them
#[derive(Args, Debug, Default, Clone)]
pub struct RecordingArgs {
    /// Record this run, whatever `history.enabled` says. Recording is on by
    /// default: a run's full results can be read later with `llmlint history <id>`.
    #[arg(long = "history", overrides_with = "no_history", action = clap::ArgAction::SetTrue)]
    pub history: bool,

    /// Do not record this run. The inverse of `--history`.
    #[arg(long = "no-history", overrides_with = "history", action = clap::ArgAction::SetTrue)]
    pub no_history: bool,

    /// Record into this directory (overrides `history.dir`). A directory is a
    /// whole history of its own: `llmlint history <question> --dir <DIR>` asks it.
    #[arg(long = "history-dir", value_name = "DIR")]
    pub history_dir: Option<PathBuf>,

    /// Keep only the newest N runs of this repository, or `none` for every run
    /// (overrides `history.max_runs`; default `none`).
    #[arg(long = "history-max-runs", value_name = "N|none", value_parser = str::parse::<crate::domain::config::MaxRuns>)]
    pub history_max_runs: Option<crate::domain::config::MaxRuns>,

    /// Keep the text of the diff judged (the default), whatever `history.diffs`
    /// says.
    #[arg(long = "history-diffs", overrides_with = "no_history_diffs", action = clap::ArgAction::SetTrue)]
    pub history_diffs: bool,

    /// Keep which files changed and not the diff's text. The inverse of
    /// `--history-diffs`.
    #[arg(long = "no-history-diffs", overrides_with = "history_diffs", action = clap::ArgAction::SetTrue)]
    pub no_history_diffs: bool,
}
// llmlint: ignore-end[invalid_states_unrepresentable]

/// The choice two opposite flags make, or `None` when neither was given. Each
/// overrides the other, so at most one is set: the last on the command line.
fn chosen(on: bool, off: bool) -> Option<bool> {
    match (on, off) {
        (_, true) => Some(false),
        (true, false) => Some(true),
        (false, false) => None,
    }
}

impl RecordingArgs {
    /// Whether this run was told to record itself.
    pub fn request(&self) -> RecordingRequest {
        match chosen(self.history, self.no_history) {
            Some(true) => RecordingRequest::ByFlag,
            _ => RecordingRequest::None,
        }
    }

    /// Lay these options over `settings`, which hold every lower layer.
    pub fn apply(&self, settings: &mut crate::domain::config::HistoryCfg) {
        settings.enabled = chosen(self.history, self.no_history).or(settings.enabled);
        settings.max_runs = self.history_max_runs.or(settings.max_runs);
        settings.diffs = chosen(self.history_diffs, self.no_history_diffs)
            .map(Into::into)
            .or(settings.diffs);
        if let Some(dir) = &self.history_dir {
            settings.dir = Some(dir.display().to_string());
        }
    }
}

impl LintArgs {
    /// The rationale choice from the CLI, or `None` when neither
    /// `--rationales`/`--no-rationales` was given (so the config decides). The
    /// two flags `overrides_with` each other, so the last one on the command
    /// line wins and at most one bool is set.
    pub fn rationales(&self) -> Option<bool> {
        chosen(self.rationales, self.no_rationales)
    }
}

#[derive(ValueEnum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutputFormat {
    #[default]
    Human,
    Json,
}

/// When to apply ANSI color to the human report.
#[derive(ValueEnum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorChoice {
    /// Color only when stdout is a terminal and `NO_COLOR` is unset.
    #[default]
    Auto,
    /// Always emit color, even when stdout is not a terminal.
    Always,
    /// Never emit color.
    Never,
}

impl ColorChoice {
    /// Resolve to a concrete on/off decision. `Auto` colors only an interactive
    /// terminal with `NO_COLOR` unset that is **not** an AI coding agent — a
    /// PTY-allocating agent has `is_tty == true` but captured ANSI is unreliable
    /// (Claude Code strips/mangles it and ignores `NO_COLOR`), so plain text is the
    /// safe path. `Always` still forces color (an explicit override wins over
    /// detection). The signals are injected so the resolution stays pure/testable.
    pub fn resolve(self, is_tty: bool, no_color: bool, is_agent: bool) -> bool {
        match self {
            ColorChoice::Always => true,
            ColorChoice::Never => false,
            ColorChoice::Auto => is_tty && !no_color && !is_agent,
        }
    }
}

/// When to draw the ephemeral live-progress view (rules resolving as judges
/// return). It renders to **stderr**, so stdout stays the clean report/JSON
/// channel; see `docs/design/interactive-progress.md`.
#[derive(ValueEnum, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressChoice {
    /// Show it only for an interactive human: stderr is a terminal, not CI, not an
    /// AI agent, and color is not suppressed.
    #[default]
    Auto,
    /// Force the decision on. indicatif still refuses to animate a non-terminal, so
    /// this never spams a pipe — it only overrides the CI/agent auto-suppression.
    Always,
    /// Never draw the live view.
    Never,
}

impl ProgressChoice {
    /// Resolve to a concrete show/hide decision. `Auto` requires an interactive,
    /// non-CI, non-agent terminal with color not suppressed. `Always` only needs a
    /// terminal (indicatif hides on a non-terminal regardless). Signals are
    /// injected so this stays pure and table-testable.
    pub fn resolve(self, stderr_tty: bool, is_ci: bool, is_agent: bool, color_ok: bool) -> bool {
        match self {
            ProgressChoice::Never => false,
            ProgressChoice::Always => stderr_tty,
            ProgressChoice::Auto => stderr_tty && !is_ci && !is_agent && color_ok,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_always_and_never_ignore_tty_no_color_and_agent() {
        for &tty in &[true, false] {
            for &no_color in &[true, false] {
                for &agent in &[true, false] {
                    assert!(ColorChoice::Always.resolve(tty, no_color, agent));
                    assert!(!ColorChoice::Never.resolve(tty, no_color, agent));
                }
            }
        }
    }

    #[test]
    fn color_auto_needs_a_tty_unset_no_color_and_no_agent() {
        assert!(ColorChoice::Auto.resolve(true, false, false));
        // A terminal but NO_COLOR set: off (the convention wins).
        assert!(!ColorChoice::Auto.resolve(true, true, false));
        // A terminal (e.g. a PTY-allocating agent) but agent-detected: off, since
        // captured ANSI is unreliable.
        assert!(!ColorChoice::Auto.resolve(true, false, true));
        // Not a terminal (piped/redirected): off regardless of the other signals.
        assert!(!ColorChoice::Auto.resolve(false, false, false));
        assert!(!ColorChoice::Auto.resolve(false, true, false));
    }

    #[test]
    fn progress_never_is_always_off_always_needs_only_a_tty() {
        for &ci in &[true, false] {
            for &agent in &[true, false] {
                for &ok in &[true, false] {
                    assert!(!ProgressChoice::Never.resolve(true, ci, agent, ok));
                    // Always ignores CI/agent/color but still needs a terminal
                    // (indicatif won't animate a non-terminal anyway).
                    assert!(ProgressChoice::Always.resolve(true, ci, agent, ok));
                    assert!(!ProgressChoice::Always.resolve(false, ci, agent, ok));
                }
            }
        }
    }

    /// The drift gate between `fingerprint`'s options and `lint`'s: every option
    /// `fingerprint` takes must exist on `lint` and, given the same argv, project
    /// onto exactly the `LintArgs` `lint` parses — so the digest describes the
    /// judge that `lint` invocation runs. It enumerates `fingerprint`'s options
    /// from clap itself, so a new one is checked the day it lands.
    #[test]
    fn fingerprint_options_mean_what_they_mean_for_lint() {
        use clap::CommandFactory;
        let cli = Cli::command();
        let fingerprint = cli.find_subcommand("fingerprint").unwrap();
        let mut argv: Vec<String> = Vec::new();
        for arg in fingerprint.get_arguments() {
            let Some(long) = arg.get_long() else { continue };
            // `--format` shapes fingerprint's own output and `--judgment` picks
            // which digest of the judge it prints; neither selects a judge, so
            // neither has a `lint` meaning to keep in step with.
            if matches!(long, "help" | "format" | "judgment") {
                continue;
            }
            argv.push(format!("--{long}"));
            if arg.get_action().takes_values() {
                argv.push("7".into());
            }
        }
        assert!(argv.len() > 10, "{argv:?}");
        let parse = |sub: &str| {
            Cli::try_parse_from(
                ["llmlint", sub]
                    .into_iter()
                    .map(String::from)
                    .chain(argv.iter().cloned()),
            )
            .unwrap_or_else(|e| panic!("`llmlint {sub}` refused {argv:?}: {e}"))
        };
        let Some(Command::Fingerprint(fp)) = parse("fingerprint").command else {
            panic!("not a fingerprint command")
        };
        let Some(Command::Lint(lint)) = parse("lint").command else {
            panic!("not a lint command")
        };
        assert_eq!(format!("{:?}", fp.into_lint_args()), format!("{lint:?}"));
    }

    #[test]
    fn progress_auto_requires_an_interactive_human() {
        // Interactive terminal, not CI, not an agent, color available: on.
        assert!(ProgressChoice::Auto.resolve(true, false, false, true));
        // Any one disqualifier turns it off.
        assert!(!ProgressChoice::Auto.resolve(false, false, false, true)); // not a tty
        assert!(!ProgressChoice::Auto.resolve(true, true, false, true)); // CI
        assert!(!ProgressChoice::Auto.resolve(true, false, true, true)); // agent
        assert!(!ProgressChoice::Auto.resolve(true, false, false, false)); // NO_COLOR/dumb
    }
}

#[derive(Args, Debug)]
pub struct InitArgs {
    /// Write to the user-global config dir instead of `./llmlint.yml`.
    #[arg(long)]
    pub global: bool,

    /// Embed the default prompt template in the config for customization.
    #[arg(long = "with-template")]
    pub with_template: bool,

    /// Overwrite an existing config instead of refusing.
    #[arg(long)]
    pub force: bool,

    /// Write to this path instead of the default.
    #[arg(long = "output", short = 'o', value_name = "PATH")]
    pub output: Option<PathBuf>,
}

#[derive(Args, Debug, Default)]
pub struct CheckIgnoresArgs {
    /// Files to scan. When given, they are **intersected** with the file globs
    /// (the config's, and any per-rule `files`), exactly as for `lint` — pass the
    /// changed files to scope the check in a pre-commit hook.
    pub files: Vec<PathBuf>,

    /// llmlint config file(s); repeatable. Replaces upward config discovery.
    #[arg(long = "config", short = 'c', value_name = "PATH")]
    pub config: Vec<PathBuf>,

    /// Directory to scan from (config discovery + glob root). Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,
}

#[derive(Args, Debug, Default)]
pub struct CheckVersionBumpArgs {
    /// Versioned config files to check. When given, these exact files are checked
    /// (each is only checked if it declares a top-level `version:`) — the way to
    /// guard an oddly-named plugin config no standard glob matches. Omit to check
    /// every discovered llmlint config file.
    pub files: Vec<PathBuf>,

    /// Directory to resolve config discovery + the diff from. Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,

    /// Diff backend used to detect a change. Bare `--diff` (or omitting it) uses
    /// `git`; pass a backend (`--diff git`) to choose one explicitly.
    #[arg(
        long = "diff",
        value_name = "BACKEND",
        num_args = 0..=1,
        default_missing_value = "git",
    )]
    pub diff: Option<DiffBackend>,

    /// Base the git backend compares against, instead of `HEAD`. Any git revision —
    /// a branch, tag, commit, or `A..B`/`A...B` range — so `--diff-base main`
    /// checks exactly what the current branch changed versus `main`. A plain ref
    /// uses three-dot / merge-base semantics (like a PR's "Files changed").
    #[arg(long = "diff-base", value_name = "REF")]
    pub diff_base: Option<String>,
}

#[derive(Args, Debug, Default)]
pub struct ValidateArgs {
    /// llmlint config file(s); repeatable. Replaces nested upward discovery.
    #[arg(long = "config", short = 'c', value_name = "PATH")]
    pub config: Vec<PathBuf>,

    /// Glob(s) to exclude from the files scanned for ignore directives;
    /// repeatable. Adds to the config's `files.exclude`, so `validate` scans the
    /// same set a `lint` with the same `--exclude` would.
    #[arg(long = "exclude", value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// Directory to resolve config discovery + the diff from. Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,

    /// Diff backend used by the version-bump check. Bare `--diff` (or omitting it)
    /// uses `git`; pass a backend (`--diff git`) to choose one explicitly.
    #[arg(
        long = "diff",
        value_name = "BACKEND",
        num_args = 0..=1,
        default_missing_value = "git",
    )]
    pub diff: Option<DiffBackend>,

    /// Base the version-bump check's git backend compares against, instead of
    /// `HEAD`. Any git revision — a branch, tag, commit, or `A..B`/`A...B` range.
    #[arg(long = "diff-base", value_name = "REF")]
    pub diff_base: Option<String>,
}

#[derive(Args, Debug, Default)]
pub struct LintConfigArgs {
    /// Config files to lint. When given, they are **intersected** with the
    /// bundled config-lint globs (which otherwise discover every llmlint config
    /// in the tree), so only the configs you name are judged — and a path those
    /// globs don't recognize as an llmlint config leaves its rules skipped. A
    /// path llmlint can't read as a file is an error, not a smaller run.
    pub files: Vec<PathBuf>,

    /// Glob(s) to exclude from the target files; repeatable. Adds to the config's
    /// `files.exclude` (a cwd-rooted denylist that always wins).
    #[arg(long = "exclude", value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// oneharness config file to forward via `--config` (repeatable; layered
    /// above the configured ones, later flags overriding earlier).
    #[arg(long = "oneharness-config", value_name = "PATH")]
    pub oneharness_config: Vec<PathBuf>,

    /// Override the oneharness binary (else `$LLMLINT_ONEHARNESS_BIN`, PATH, or
    /// a `oneharness` beside the llmlint executable).
    #[arg(long = "oneharness-bin", value_name = "PATH")]
    pub oneharness_bin: Option<String>,

    /// Default judge model, forwarded to oneharness.
    #[arg(long = "model", value_name = "NAME")]
    pub model: Option<String>,

    /// Schema-validation re-prompt budget (oneharness `--schema-max-retries`).
    #[arg(long = "schema-max-retries", value_name = "N")]
    pub schema_max_retries: Option<u32>,

    /// Require a `rationale` for every rule's verdict (the default). Use
    /// `--no-rationales` to turn rationales off.
    #[arg(long = "rationales", overrides_with = "no_rationales", action = clap::ArgAction::SetTrue)]
    pub rationales: bool,

    /// Disable rationales for this run. The inverse of `--rationales`.
    #[arg(long = "no-rationales", overrides_with = "rationales", action = clap::ArgAction::SetTrue)]
    pub no_rationales: bool,

    /// Output format.
    #[arg(long = "format", value_enum, default_value_t = OutputFormat::Human)]
    pub format: OutputFormat,

    /// When to colorize the human report (`auto`/`always`/`never`).
    #[arg(long = "color", value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,

    /// Increase output detail (repeatable). `-v` itemizes passed/skipped rules and
    /// prints the oneharness debug view to stderr.
    #[arg(long = "verbose", short = 'v', action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Maximum judges to run in parallel.
    #[arg(long = "max-parallel", value_name = "N")]
    pub max_parallel: Option<usize>,

    /// Per-judge timeout in seconds (default 600).
    #[arg(long = "timeout", value_name = "SECS")]
    pub timeout: Option<u64>,

    /// Directory to lint from (config discovery + the harness cwd). Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,

    /// Review only the changed config files, with each one's diff added to the
    /// judge prompt so it focuses on the changed lines. A config with an empty
    /// diff vs the base is skipped with no model call. Bare `--diff` uses the
    /// `git` backend (compared against `HEAD`); pass a backend (`--diff git`) to
    /// choose one explicitly.
    #[arg(
        long = "diff",
        value_name = "BACKEND",
        num_args = 0..=1,
        default_missing_value = "git",
    )]
    pub diff: Option<DiffBackend>,

    /// Base the `--diff` git backend compares against, instead of `HEAD`. Any git
    /// revision — a branch, tag, commit, or `A..B`/`A...B` range. A plain ref uses
    /// three-dot / merge-base semantics (like a PR's "Files changed"); an `A..B`
    /// range is passed to git as-is. Requires `--diff`.
    #[arg(long = "diff-base", value_name = "REF", requires = "diff")]
    pub diff_base: Option<String>,

    #[command(flatten)]
    pub recording: RecordingArgs,
}

impl LintConfigArgs {
    /// Project onto the shared [`LintArgs`] so the `lint-config` subcommand can
    /// reuse the full lint engine. The config source is fixed (the bundled
    /// config-lint plugin, loaded separately), so `--config`, `--prompt-template`,
    /// and the `--agent`/`--rule` selectors are intentionally not exposed here.
    pub fn into_lint_args(self) -> LintArgs {
        LintArgs {
            files: self.files,
            exclude: self.exclude,
            oneharness_config: self.oneharness_config,
            oneharness_bin: self.oneharness_bin,
            model: self.model,
            schema_max_retries: self.schema_max_retries,
            rationales: self.rationales,
            no_rationales: self.no_rationales,
            format: self.format,
            color: self.color,
            verbose: self.verbose,
            max_parallel: self.max_parallel,
            timeout: self.timeout,
            cwd: self.cwd,
            diff: self.diff,
            diff_base: self.diff_base,
            recording: self.recording,
            ..Default::default()
        }
    }
}

/// The `lint` options that select or change the judge, with the same meaning and
/// precedence they have for `lint` (see [`FingerprintArgs::into_lint_args`]).
#[derive(Args, Debug, Default)]
pub struct FingerprintArgs {
    /// llmlint config file(s); repeatable. Replaces nested upward discovery.
    #[arg(long = "config", short = 'c', value_name = "PATH")]
    pub config: Vec<PathBuf>,

    /// oneharness config file to forward via `--config` (repeatable; layered
    /// above the configured ones, later flags overriding earlier).
    #[arg(long = "oneharness-config", value_name = "PATH")]
    pub oneharness_config: Vec<PathBuf>,

    /// Override the oneharness binary (else `$LLMLINT_ONEHARNESS_BIN`, PATH, or
    /// a `oneharness` beside the llmlint executable). Its path is not hashed.
    #[arg(long = "oneharness-bin", value_name = "PATH")]
    pub oneharness_bin: Option<String>,

    /// Default judge model (overrides config `oneharness.model`).
    #[arg(long = "model", value_name = "NAME")]
    pub model: Option<String>,

    /// Override the master prompt template with this file's contents.
    #[arg(long = "prompt-template", value_name = "PATH")]
    pub prompt_template: Option<PathBuf>,

    /// Schema-validation re-prompt budget (overrides config
    /// `oneharness.schema_max_retries`).
    #[arg(long = "schema-max-retries", value_name = "N")]
    pub schema_max_retries: Option<u32>,

    /// Require a `rationale` for every rule's verdict (overrides config).
    #[arg(long = "rationales", overrides_with = "no_rationales", action = clap::ArgAction::SetTrue)]
    pub rationales: bool,

    /// Disable rationales (overrides config). The inverse of `--rationales`.
    #[arg(long = "no-rationales", overrides_with = "rationales", action = clap::ArgAction::SetTrue)]
    pub no_rationales: bool,

    /// The most characters any one judge prompt may hold (overrides config
    /// `max_prompt_chars`).
    #[arg(long = "max-prompt-chars", value_name = "N")]
    pub max_prompt_chars: Option<std::num::NonZeroU64>,

    /// Directory to lint from (config discovery + the harness cwd). Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,

    /// Print the judgment digest instead: what the judge is asked and the
    /// settings oneharness reports can change its answer (its `answer_settings`,
    /// oneharness >= 0.38.2), leaving out how the judge is routed — llmlint's and
    /// oneharness's versions, the oneharness config files' text, paths and
    /// `extends` chain, and every routing setting. A key for whether a past
    /// verdict still stands; the default digest stays the key for replaying one.
    #[arg(long = "judgment")]
    pub judgment: bool,

    /// Output format. `human` (the default) prints the digest alone, one line of
    /// 64 lowercase hex. `json` prints `{"fingerprint": <digest>,
    /// "oneharness_config_files": [...]}`, adding every oneharness config file the
    /// judge run would read as `oneharness config` resolves them (named, discovered
    /// and `extends` parents, absolute), so a tool can find them without
    /// re-implementing oneharness's discovery.
    #[arg(long = "format", value_enum, default_value_t = OutputFormat::Human)]
    pub format: OutputFormat,
}

impl FingerprintArgs {
    /// Project onto [`LintArgs`], so every option resolves through the very code
    /// `lint` uses and so means exactly what it means there.
    pub fn into_lint_args(self) -> LintArgs {
        LintArgs {
            config: self.config,
            oneharness_config: self.oneharness_config,
            oneharness_bin: self.oneharness_bin,
            model: self.model,
            prompt_template: self.prompt_template,
            schema_max_retries: self.schema_max_retries,
            rationales: self.rationales,
            no_rationales: self.no_rationales,
            max_prompt_chars: self.max_prompt_chars,
            cwd: self.cwd,
            ..Default::default()
        }
    }
}

#[derive(Args, Debug, Default)]
pub struct ConfigArgs {
    /// llmlint config file(s); repeatable. Replaces nested upward discovery.
    #[arg(long = "config", short = 'c', value_name = "PATH")]
    pub config: Vec<PathBuf>,

    /// Also emit a `sources` block mapping every rule, agent, and setting to the
    /// file (or plugin URL) it comes from — the path to edit it (a rule also
    /// names any field an `override` pulled from elsewhere). This is the way to
    /// discover where to change something; for one item, `llmlint where <path>`
    /// is more direct. Adds a `local_files` list too: every local file the load
    /// read — each config (with whether it was discovered by its directory) and
    /// each local `plugins:` file (with the config that named it and the entry
    /// as written) — and a `config_names` list, the file names nested discovery
    /// looks for.
    #[arg(long = "sources")]
    pub sources: bool,

    /// Directory to resolve config discovery from. Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,
}

#[derive(Args, Debug, Default)]
pub struct WhereArgs {
    /// The config path to locate. A top-level setting (`version`,
    /// `oneharness.model`, `files`, …), `agents.<name>`, `rules.<name>`, or a
    /// single field of a rule, `rules.<name>.<field>` (e.g.
    /// `rules.no_secrets.judges`) to find the file an `override` set it in.
    #[arg(value_name = "PATH")]
    pub path: String,

    /// llmlint config file(s); repeatable. Replaces upward discovery.
    #[arg(long = "config", short = 'c', value_name = "PATH")]
    pub config: Vec<PathBuf>,

    /// Directory to resolve config discovery from. Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,
}

#[derive(Args, Debug, Default)]
#[command(group(clap::ArgGroup::new("target").required(true).args(["files", "diff", "all"])))]
pub struct RulesArgs {
    /// Paths to list the rules for (relative to the working directory, or
    /// absolute); they need not exist. Matched as path strings exactly as `lint`
    /// matches files named on its command line.
    #[arg(long = "files", value_name = "PATH", num_args = 1..)]
    pub files: Vec<PathBuf>,

    /// List the rules for the changed paths `lint --diff` would judge against
    /// BASE (a git revision or `A..B` range; default: the config's `diff_base`,
    /// else `HEAD`). Deleted paths contribute no rule.
    #[arg(long = "diff", value_name = "BASE", num_args = 0..=1)]
    pub diff: Option<Option<String>>,

    /// List every rule the configs in force declare, with its text, source and
    /// line, whatever files it covers: the `rule-set` document. Needs no recorded
    /// run.
    #[arg(
        long = "all",
        conflicts_with = "exclude",
        action = clap::ArgAction::SetTrue,
        value_parser = clap::builder::BoolValueParser::new().map(RulesAsked::from),
    )]
    pub all: RulesAsked,

    /// Accepted with `--all`, as every history question takes it. The rules come
    /// from the configs, so the history in DIR is not opened.
    #[arg(long = "dir", value_name = "DIR", requires = "all")]
    pub dir: Option<PathBuf>,

    /// Glob(s) to exclude, added to the config's `files.exclude`; repeatable.
    #[arg(long = "exclude", value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// llmlint config file(s); repeatable. Replaces nested upward discovery.
    #[arg(long = "config", short = 'c', value_name = "PATH")]
    pub config: Vec<PathBuf>,

    /// Output format. Default: `markdown` on a terminal, `json` otherwise.
    #[arg(long = "format", value_enum)]
    pub format: Option<RulesFormat>,

    /// Directory to resolve config discovery and paths from. Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,
}

/// Which rules `llmlint rules` lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RulesAsked {
    /// Those that would judge the paths given.
    #[default]
    Judging,
    /// Every rule declared.
    All,
}

impl From<bool> for RulesAsked {
    fn from(all: bool) -> Self {
        match all {
            true => RulesAsked::All,
            false => RulesAsked::Judging,
        }
    }
}

/// How `llmlint rules` prints its document.
#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulesFormat {
    /// The document as JSON: a `RulesDocument` (`schema_version` 1), or with
    /// `--all` a `rule-set`.
    Json,
    /// Text for a person: a Markdown section with one subsection per agent with its
    /// framing, then each of its rules as a heading with its description, or with
    /// `--all` each rule set with its rules.
    #[value(alias = "human")]
    Markdown,
}

#[derive(Args, Debug, Default)]
pub struct DoctorArgs {
    /// Also run a tool-execution probe: a real, billed harness call that reads a
    /// temp file and reports it, confirming the harness *executes* tools inline
    /// rather than deferring them to a controller. Off by default (the version
    /// check is free; the probe costs a model call).
    #[arg(long = "probe")]
    pub probe: bool,

    /// Harness id to probe (else oneharness's configured default). Only used
    /// with `--probe`.
    #[arg(long = "harness", value_name = "ID")]
    pub harness: Option<String>,

    /// Model for the probe, forwarded to oneharness. Only used with `--probe`.
    #[arg(long = "model", value_name = "MODEL")]
    pub model: Option<String>,

    /// Probe timeout in seconds (default 120). Only used with `--probe`.
    #[arg(long = "timeout", value_name = "SECS", default_value_t = 120)]
    pub timeout: u64,

    /// Override the oneharness binary (else `$LLMLINT_ONEHARNESS_BIN`, PATH, or
    /// a `oneharness` beside the llmlint executable).
    #[arg(long = "oneharness-bin", value_name = "PATH")]
    pub oneharness_bin: Option<String>,
}

#[derive(Args, Debug, Default)]
#[command(args_conflicts_with_subcommands = true)]
pub struct HistoryArgs {
    #[command(subcommand)]
    pub question: Option<HistoryQuestion>,

    /// The run id to show (or `latest` for the most recent run). Omit to list
    /// recent runs instead.
    #[arg(value_name = "ID")]
    pub id: Option<String>,

    /// Show only rules with this outcome: `pass`, `fail`, `skipped`, or
    /// `not_relevant`. Repeatable (any match is shown). Requires an id.
    #[arg(long = "status", value_name = "STATUS")]
    pub status: Vec<String>,

    /// Show only these named rules. Repeatable. Requires an id.
    #[arg(long = "rule", value_name = "NAME")]
    pub rule: Vec<String>,

    /// Print only the filesystem path — the run's JSON record when an id is given,
    /// else the history directory — and nothing else, for scripting.
    #[arg(long = "path")]
    pub path: bool,

    /// Output format. `human` (default) prints a readable summary; `json` prints
    /// the raw record (or, when listing, a JSON array of run summaries).
    #[arg(long = "format", value_enum, default_value_t = OutputFormat::Human)]
    pub format: OutputFormat,

    /// Only runs labelled KEY=VALUE (see `lint --label`); repeatable, and every
    /// pair must match with an equal value. Filters the listing (newest first,
    /// `--limit` applied after filtering), resolves `latest` to the newest
    /// matching run, and shows an explicit id only when that run matches.
    #[arg(long = "label", value_name = "KEY=VALUE")]
    pub label: Vec<String>,

    /// When listing runs, show at most this many (most recent first; default 20;
    /// counted after any `--label` filter). Ignored when an id is given.
    #[arg(long = "limit", value_name = "N")]
    pub limit: Option<usize>,

    /// Read history from this directory, overriding the config `history.dir`, the
    /// `LLMLINT_HISTORY_DIR` env var, and the platform default.
    #[arg(long = "dir", value_name = "DIR")]
    pub dir: Option<PathBuf>,

    /// Directory to resolve config discovery from (to read `history.dir`).
    /// Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,

    /// Accepted as every history question takes it. These are the records of this
    /// machine's own runs, so no discovery plugin adds to them.
    #[command(flatten)]
    pub discovery: DiscoveryArgs,
}

/// Which discovery plugins a history command answers over.
#[derive(Args, Debug, Default, Clone)]
pub struct DiscoveryArgs {
    /// Answer over this discovery plugin beside this machine's own history, in
    /// place of those `LLMLINT_HISTORY_DISCOVERY` or the user-level config
    /// registers: one JSON entry, `{"name": …, "command": […], "env": […]}`;
    /// repeatable.
    #[arg(long = "discovery", value_name = "JSON")]
    pub discovery: Vec<String>,

    /// Answer over this machine's own history alone.
    #[arg(long = "no-discovery", conflicts_with = "discovery")]
    pub no_discovery: bool,
}

impl DiscoveryArgs {
    /// The plugins these flags give, or `None` where they leave it to the layers
    /// below.
    pub fn given(&self) -> crate::errors::Result<Option<Vec<crate::discovery::DiscoveryPlugin>>> {
        if self.discovery.is_empty() && !self.no_discovery {
            return Ok(None);
        }
        crate::io::history::registered::from_flags(&self.discovery).map(Some)
    }
}

/// A question about the runs recorded.
#[derive(Subcommand, Debug)]
pub enum HistoryQuestion {
    /// Every repository recorded, with its runs, its rules and how many of them
    /// failed when last evaluated.
    Overview(OverviewArgs),
    /// The runs, newest first.
    Runs(RunsArgs),
    /// One run whole: what it judged, every rule in force and how each came out.
    Run(RunArgs),
    /// The change one run judged, with its text.
    Diff(RunArgs),
    /// The whole transcript behind a verdict, from oneharness's own history.
    Conversation(ConversationArgs),
    /// Every rule recorded, with how each has fared.
    Rules(RuleListArgs),
    /// One rule's history: when it was judged, on what change, and how it came out.
    Rule(RuleArgs),
    /// How much disk the history takes, and whose runs take it.
    Usage(AskArgs),
    /// Remove runs, and the texts and diffs no other run needs. Says what it would
    /// remove, and removes nothing, until given `--yes`.
    Prune(PruneArgs),
    /// Ask every discovery plugin for what is new since it was last asked, all side
    /// by side, and say where each stands.
    Refresh(RefreshArgs),
}

/// What every history question takes.
#[derive(Args, Debug, Default, Clone)]
pub struct AskArgs {
    /// Output format. `human` (default) is for a person; `json` prints the
    /// question's document (`llmlint schema` lists them).
    #[arg(long = "format", value_enum, default_value_t = OutputFormat::Human)]
    pub format: OutputFormat,

    /// Ask the history in this directory, overriding `LLMLINT_HISTORY_DIR`, the
    /// config `history.dir` and the platform default.
    #[arg(long = "dir", value_name = "DIR")]
    pub dir: Option<PathBuf>,

    /// Directory to resolve config discovery from (to read `history.dir`).
    /// Default: cwd.
    #[arg(long = "cwd", value_name = "DIR")]
    pub cwd: Option<PathBuf>,

    /// Ask the discovery plugins for what is new before answering, as `history
    /// refresh` does. Without it an answer is given at once, from what they gave
    /// when last asked.
    #[arg(long = "refresh")]
    pub refresh: bool,

    #[command(flatten)]
    pub discovery: DiscoveryArgs,
}

/// Which source of history to keep to.
#[derive(Args, Debug, Default, Clone)]
pub struct DiscoveredByArgs {
    /// Only what came through this: `local`, this machine's own history, or the
    /// name of a discovery plugin.
    #[arg(long = "discovered-by", value_name = "NAME", value_parser = held::<DiscoveredBy>)]
    pub discovered_by: Option<DiscoveredBy>,
}

#[derive(Args, Debug)]
pub struct RefreshArgs {
    #[command(flatten)]
    pub only: DiscoveredByArgs,
    #[command(flatten)]
    pub ask: AskArgs,
}

/// Read a flag's value as `T` holds it.
fn held<T: TryFrom<String, Error = String>>(text: &str) -> std::result::Result<T, String> {
    T::try_from(text.to_string())
}

fn label(text: &str) -> std::result::Result<Label, String> {
    labels::parse_entry(text, labels::FLAG).map_err(|e| e.to_string())
}

fn outcome(text: &str) -> std::result::Result<Outcome, String> {
    serde_json::from_value(serde_json::Value::from(text.replace('-', "_")))
        .map_err(|_| "expected pass, fail, not_relevant, skipped, ignored or errored".to_string())
}

/// Which runs count.
#[derive(Args, Debug, Default, Clone)]
pub struct RunFilterArgs {
    /// Only this repository (`host/owner/name`); repeatable, any of them.
    #[arg(long = "repository", value_name = "REPOSITORY", value_parser = held::<RepositoryId>)]
    pub repository: Vec<RepositoryId>,

    /// Only runs labelled KEY=VALUE, by `lint --label` or in the harness's own
    /// history (`ONEHARNESS_HISTORY_LABELS`); repeatable, all of them.
    #[arg(long = "label", value_name = "KEY=VALUE", value_parser = label)]
    pub label: Vec<Label>,

    /// Only runs this oneharness session judged in, by its name or by the id of one
    /// of its records.
    #[arg(long = "session", value_name = "SESSION", value_parser = held::<SessionId>)]
    pub session: Option<SessionId>,

    /// Only what holds this text, in any letter case.
    #[arg(long = "search", value_name = "TEXT")]
    pub search: Option<String>,

    /// From this day or UTC moment on (`2026-07-05`, `2026-07-05T14:22:10Z`).
    /// Without it and `--until`, the last 90 days.
    #[arg(long = "since", value_name = "DATE", value_parser = str::parse::<Moment>)]
    pub since: Option<Moment>,

    /// Up to and including this day or UTC moment.
    #[arg(long = "until", value_name = "DATE", value_parser = str::parse::<Moment>)]
    pub until: Option<Moment>,

    #[command(flatten)]
    pub only: DiscoveredByArgs,
}

/// Which evaluations count.
#[derive(Args, Debug, Default, Clone)]
pub struct EvaluationFilterArgs {
    /// Only rules this file declares, by its id as `history rules` gives it;
    /// repeatable, any of them.
    #[arg(long = "source", value_name = "SOURCE", value_parser = held::<SourceId>)]
    pub source: Vec<SourceId>,

    /// Only this rule, by id or name; repeatable, any of them.
    #[arg(long = "rule", value_name = "RULE", value_parser = str::parse::<RuleSelector>)]
    pub rule: Vec<RuleSelector>,

    /// Only rules that came out this way: `pass`, `fail`, `not_relevant`,
    /// `skipped`, `ignored` or `errored`; repeatable, any of them.
    #[arg(long = "outcome", value_name = "OUTCOME", value_parser = outcome)]
    pub outcome: Vec<Outcome>,
}

/// Which page of a list to give.
#[derive(Args, Debug, Default, Clone)]
pub struct PageArgs {
    /// Start after the page that gave this as its `next_cursor`.
    #[arg(long = "cursor", value_name = "CURSOR", value_parser = held::<PageCursor>)]
    pub cursor: Option<PageCursor>,

    /// Give at most this many (default 100).
    #[arg(long = "limit", value_name = "N")]
    pub limit: Option<std::num::NonZeroUsize>,
}

#[derive(Args, Debug)]
pub struct OverviewArgs {
    #[command(flatten)]
    pub runs: RunFilterArgs,
    #[command(flatten)]
    pub evaluations: EvaluationFilterArgs,
    #[command(flatten)]
    pub ask: AskArgs,
}

#[derive(Args, Debug)]
pub struct RunsArgs {
    #[command(flatten)]
    pub runs: RunFilterArgs,
    #[command(flatten)]
    pub evaluations: EvaluationFilterArgs,
    /// The order of the list.
    #[arg(long = "sort", value_enum, default_value_t)]
    pub sort: RunSort,
    #[command(flatten)]
    pub page: PageArgs,
    #[command(flatten)]
    pub ask: AskArgs,
}

#[derive(Args, Debug)]
pub struct RunArgs {
    /// The run's id, or `latest`.
    #[arg(value_name = "ID", value_parser = str::parse::<RunSelector>)]
    pub id: RunSelector,
    #[command(flatten)]
    pub ask: AskArgs,
}

#[derive(Args, Debug)]
pub struct ConversationArgs {
    /// The run's id, or `latest`.
    #[arg(value_name = "ID", value_parser = str::parse::<RunSelector>)]
    pub id: RunSelector,
    /// Which of the run's `conversations`, from 0.
    #[arg(value_name = "INDEX")]
    pub index: u32,
    #[command(flatten)]
    pub ask: AskArgs,
}

#[derive(Args, Debug)]
pub struct RuleListArgs {
    #[command(flatten)]
    pub runs: RunFilterArgs,
    #[command(flatten)]
    pub evaluations: EvaluationFilterArgs,
    /// The order of the list.
    #[arg(long = "sort", value_enum, default_value_t)]
    pub sort: RuleSort,
    #[command(flatten)]
    pub page: PageArgs,
    #[command(flatten)]
    pub ask: AskArgs,
}

#[derive(Args, Debug)]
pub struct RuleArgs {
    /// The rule's id, or its name where only one rule has it.
    #[arg(value_name = "RULE", value_parser = str::parse::<RuleSelector>)]
    pub rule: RuleSelector,
    #[command(flatten)]
    pub runs: RunFilterArgs,
    /// Only evaluations that came out this way; repeatable, any of them.
    #[arg(long = "outcome", value_name = "OUTCOME", value_parser = outcome)]
    pub outcome: Vec<Outcome>,
    /// The order of the evaluations.
    #[arg(long = "sort", value_enum, default_value_t)]
    pub sort: EvaluationSort,
    #[command(flatten)]
    pub page: PageArgs,
    #[command(flatten)]
    pub ask: AskArgs,
}

#[derive(Args, Debug)]
#[command(group(clap::ArgGroup::new("which").required(true).args(["before", "keep", "run"])))]
pub struct PruneArgs {
    /// Runs before this day or UTC moment.
    #[arg(long = "before", value_name = "DATE", value_parser = str::parse::<Moment>)]
    pub before: Option<Moment>,

    /// All but the newest N runs of each repository.
    #[arg(long = "keep", value_name = "N")]
    pub keep: Option<usize>,

    /// These runs, by id. One that is not there counts as removed.
    #[arg(long = "run", value_name = "ID", num_args = 1.., value_parser = held::<RunId>)]
    pub run: Vec<RunId>,

    /// Only this repository's runs (`host/owner/name`).
    #[arg(long = "repository", value_name = "REPOSITORY", value_parser = held::<RepositoryId>)]
    pub repository: Option<RepositoryId>,

    /// Remove them. Without it nothing is removed.
    #[arg(
        long = "yes",
        action = clap::ArgAction::SetTrue,
        value_parser = clap::builder::BoolValueParser::new().map(PruneMode::from),
    )]
    pub yes: PruneMode,

    #[command(flatten)]
    pub ask: AskArgs,
}

#[derive(Args, Debug)]
pub struct SchemaArgs {
    /// The document. Omitted: every document, in one schema whose `properties`
    /// map each name to its type.
    #[arg(value_enum, value_name = "NAME")]
    pub name: Option<DocumentName>,
}

#[derive(Args, Debug)]
pub struct PluginsArgs {
    #[command(subcommand)]
    pub command: Option<PluginsCommand>,

    /// Read (or clear) this cache directory, overriding `LLMLINT_CACHE_DIR` and
    /// the platform default. Accepted on either side of the verb.
    #[arg(long = "dir", value_name = "DIR", global = true)]
    pub dir: Option<PathBuf>,

    /// Output format. `human` (default) prints one line per cached entry;
    /// `json` prints the same fields as a machine-readable document. Accepted on
    /// either side of the verb.
    #[arg(long = "format", value_enum, default_value_t = OutputFormat::Human, global = true)]
    pub format: OutputFormat,
}

#[derive(Subcommand, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginsCommand {
    /// List every cached plugin entry (the default).
    List,
    /// Remove every cached plugin entry, so the next run refetches.
    Clear,
}
