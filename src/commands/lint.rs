//! `llmlint lint` (the default): load config, resolve files, plan judge runs,
//! drive oneharness in parallel, aggregate votes, and report.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::thread;

use indicatif::ProgressDrawTarget;

use crate::cli::{ColorChoice, LintArgs, OutputFormat};
use crate::commands::ignores;
use crate::commands::progress::{LiveStatus, ProgressView};
use crate::commands::recording::{self, Identity, Judged, Subject};
use crate::domain::config::{validate, Config, RelevanceMode, Rule};
use crate::domain::ignore::Suppressions;
use crate::domain::labels::{self, Labels};
use crate::domain::plan::{self, JudgeRun, PlanContext, SkipReason};
use crate::domain::report::{Report, RunWarning};
use crate::domain::rule_listing::RuleName;
use crate::domain::template::{self};
use crate::domain::verdict::{Outcome, RuleOutcome, RuleVerdict};
use crate::domain::{applicability, attribution, diffmodel, ignore, promptsize, schema, vote};
use crate::errors::{io_err, Error, Result};
use crate::history::documents::{self, CommandName, RunId};
use crate::io::configfs::RuleScope;
use crate::io::rule_set::Declarations;
use crate::io::{assets, configfs, diff, env, files, history, oneharness};

const DEFAULT_BATCH_SIZE: usize = 20;
const DEFAULT_TIMEOUT: u64 = 600;
const DEFAULT_MAX_PARALLEL: usize = 8;
const PROMPT_TRIGGER: &str =
    "Evaluate each rule against the target files and respond with the structured verdict object.";
/// How many times a judge whose verdict strays outside a rule's file scope is
/// asked to rework its answer before llmlint drops the wrong-file violations
/// deterministically. One corrective round catches an honest slip without
/// looping on a judge that won't comply.
const MAX_REWORKS: usize = 1;

pub fn run(args: LintArgs) -> Result<i32> {
    let cwd = resolve_cwd(&args.cwd)?;

    // Explicit CLI files relevance-gate the subtree cascade: linting specific
    // files never loads an unrelated subtree's config (see `load_with_targets`).
    let loaded = configfs::load_with_targets(&args.config, &cwd, &args.files)?;
    run_loaded(loaded, cwd, args, "lint")
}

/// Resolve the working directory for a run: the `--cwd` override, else the
/// process cwd. Shared by `lint` and the `lint-config` subcommand.
pub(crate) fn resolve_cwd(arg: &Option<PathBuf>) -> Result<PathBuf> {
    match arg {
        Some(d) => Ok(d.clone()),
        None => std::env::current_dir().map_err(|e| Error::Io(e.to_string())),
    }
}

/// Drive a lint from an already-loaded config. Split out from [`run`] so the
/// `lint-config` subcommand can hand in the bundled config-lint config (loaded
/// without discovery) and reuse the entire engine — validation, planning,
/// judging, voting, and reporting — unchanged.
pub(crate) fn run_loaded(
    loaded: configfs::Loaded,
    cwd: PathBuf,
    args: LintArgs,
    command: &str,
) -> Result<i32> {
    let mut scopes = loaded.scopes;
    let sources = loaded.sources;
    let plugins = loaded.plugins;
    let declarations = Declarations {
        provenance: loaded.provenance,
        documents: loaded.documents,
        local_files: loaded.local_files,
    };
    let mut config = loaded.config;
    // Run labels are validated first, so a malformed one (from either layer) is
    // a usage error before anything is judged or recorded.
    let env_labels = match std::env::var(labels::ENV_VAR) {
        Ok(text) => Some(text),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err(Error::Env {
                var: labels::ENV_VAR.to_string(),
                message: "value is not valid UTF-8".to_string(),
            })
        }
    };
    let labels = labels::resolve(env_labels.as_deref(), &args.label)?;
    validate(&config)?;
    validate_filters(&config, &args)?;
    // Fold the `LLMLINT_*` env overrides into the merged config *before* the CLI
    // overlay, so the uniform precedence is CLI > env > config > default. A
    // malformed env value (e.g. a non-numeric timeout) is a boundary error here,
    // never a silent skip.
    let pre_files = config.files.clone();
    env::apply_overrides(&mut config)?;
    // Overlay CLI overrides onto the merged config so every top-level arg can be
    // set on the command line, with the CLI winning over the config (which in
    // turn won over its plugins). After this, downstream (planning, schema,
    // template) reads the single effective config.
    apply_cli_overrides(&mut config, &args)?;
    // `validate` above saw the file layers only; an env-set placeholder pattern
    // is refused here, still before any judge is called.
    let placeholder = config.rationale_placeholder_refusal()?;
    // An env/CLI override of the session `files` filter must reach the per-rule
    // scopes captured at load, or a `files.include` override would change the
    // reported config but not what session-level rules target.
    if config.files != pre_files {
        ignores::retarget_session_scopes(&mut scopes, &cwd, &config.files);
    }
    let session_rationales = config.rationales_default();

    // Explicit `FILES` are validated first — before rule selection, planning, or
    // any (paid) judge call — so a path that names nothing costs nothing.
    let cli_files = files::from_cli(&cwd, &args.files);
    check_cli_files(&cwd, &cli_files, &args, &config)?;

    let settings = history::resolve(&config, args.recording.request());
    let command = CommandName::try_from(command.to_string()).map_err(Error::Io)?;
    let identity = Identity {
        command: &command,
        config_files: &sources,
        labels: &labels,
    };
    // Gathered only for a run that is kept, and never a reason to fail one.
    let subject = |diffs: &BTreeMap<PathBuf, String>, judged: &BTreeSet<PathBuf>| {
        settings.enabled.then(|| {
            let diff = args.diff.map(|backend| {
                let files: Vec<PathBuf> = judged.iter().cloned().collect();
                let between =
                    diff::provider(backend, config.diff_base.clone()).endpoints(&cwd, &files);
                (
                    between,
                    diffs
                        .iter()
                        .filter(|(path, _)| judged.contains(*path))
                        .collect(),
                )
            });
            Subject::gather(&cwd, &config, &scopes, &declarations, diff)
        })
    };

    let selected = select_rules(&config, &args);
    if selected.is_empty() {
        let report = Report::new(Vec::new(), Vec::new());
        let subject = subject(&BTreeMap::new(), &BTreeSet::new());
        return Ok(finish(
            &report,
            &args,
            &settings,
            &identity,
            subject,
            Judged::default(),
        ));
    }

    let master_template = config
        .prompt_template
        .clone()
        .unwrap_or_else(|| assets::DEFAULT_TEMPLATE.to_string());

    let mut resolved = Vec::new();
    // Rules declared statically not relevant (`relevance: false`) never reach a
    // judge — they are reported as not relevant directly.
    let mut not_relevant: Vec<String> = Vec::new();
    for rule in &selected {
        let relevance = match rule.relevance_mode() {
            RelevanceMode::Never => {
                not_relevant.push(rule.name.clone());
                continue;
            }
            RelevanceMode::Always => None,
            RelevanceMode::Conditional(cond) => Some(cond),
        };
        let agent_name = rule.agent.clone().unwrap_or_else(|| "default".to_string());
        // Every selected rule has a scope; `scopes_of` falls back to cwd defensively.
        let rule_scopes = ignores::scopes_of(&scopes, rule, &cwd, &config);
        let target = ignores::resolve_rule_files(
            &cwd,
            rule,
            &cli_files,
            &rule_scopes,
            &config.files.exclude,
        )?;
        resolved.push(plan::ResolvedRule {
            name: rule.name.clone(),
            description: rule.description.clone(),
            judges: rule.judges(),
            agent: agent_name,
            files: target,
            rationale: rule.wants_rationale(session_rationales),
            relevance,
            require_line_attribution: rule.requires_line_attribution(),
        });
    }

    // Under `--diff`, compute each target file's changed-line diff once (at the
    // I/O boundary) so every judge prompt can show exactly what changed, *and* so
    // the run can be restricted to the changed files. The backend is selected
    // behind the `DiffProvider` trait, comparing against `--diff-base` (a
    // branch/tag/commit/range) or the backend default; an unchanged file simply
    // has no entry. Absent the flag this is empty and nothing renders.
    let diffs: BTreeMap<PathBuf, String> = match args.diff {
        Some(backend) => {
            // Diff every glob-resolved target once. The base is the effective
            // config value: `--diff-base` already won over a config `diff_base`
            // in `apply_cli_overrides`; `None` leaves the backend's built-in
            // default (`HEAD` for git).
            let all: Vec<PathBuf> = resolved
                .iter()
                .flat_map(|r| r.files.iter().cloned())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            target_diffs(backend, &config, &cwd, &selected, &scopes, &all)?
        }
        None => BTreeMap::new(),
    };
    // With `--diff` active, the default target set is the **intersection** of the
    // changed files with the configured globs — never the whole glob set. Narrow
    // each rule's files to what actually changed against the base (and still
    // exists on disk): an unchanged file has no diff and is dropped without a
    // model call, and a deleted path has a diff but no file the harness could
    // read, so it is dropped too. A rule left with no files becomes a skip in
    // planning, so an empty intersection is a clean, model-free exit 0.
    // Files that matched the configured globs but are dropped by the diff narrowing
    // (unchanged vs the base, or a deleted path) — captured so the plan explanation
    // can state that the glob set was larger than what's actually linted, instead of
    // silently showing a smaller set. Empty without `--diff`.
    let mut diff_excluded: Vec<String> = Vec::new();
    if args.diff.is_some() {
        let before: BTreeSet<PathBuf> = resolved
            .iter()
            .flat_map(|r| r.files.iter().cloned())
            .collect();
        restrict_to_changed(&mut resolved, &diffs, &cwd);
        let after: BTreeSet<PathBuf> = resolved
            .iter()
            .flat_map(|r| r.files.iter().cloned())
            .collect();
        diff_excluded = before
            .difference(&after)
            .map(|p| files::to_slash(p))
            .collect();
    }

    // Reject malformed inline `llmlint: ignore` directives in the (now
    // diff-narrowed) target files before spending any judge calls. Honoring
    // well-formed ones is the judge's job (the default template tells it how);
    // their *structure* is enforced here so a typo'd or reason-less ignore fails
    // loudly instead of silently doing nothing. This is the same check
    // `llmlint check-ignores` runs standalone, so the fast static loop and the
    // full run never disagree. `--no-ignore-check` skips *only* this structural
    // gate (honoring below is untouched): a pipeline that already runs `validate`
    // as its own step needn't re-check here, and can then judge files that
    // legitimately hold *example* directives without the gate tripping on them.
    let targets: BTreeSet<PathBuf> = resolved
        .iter()
        .flat_map(|r| r.files.iter().cloned())
        .collect();
    let known = ignores::known_rules(&config);
    let mut warnings: Vec<RunWarning> = Vec::new();
    if !args.no_ignore_check {
        let policy = config.unknown_rule_ignores.unwrap_or_default();
        for (path, unknown) in ignores::check(&cwd, &targets, &known, &plugins, policy)? {
            warnings.push(RunWarning::UnknownRuleIgnore {
                path,
                line: unknown.line,
                rule: unknown.rule,
            });
        }
    }

    // Parse each target file's well-formed inline ignores into line-span
    // suppressions, keyed by the file's slash path. After a judge answers, any
    // violation an ignore covers is dropped deterministically — llmlint honors
    // the directives itself rather than trusting the judge to (the default
    // template still documents line/block ignores as a backstop).
    // In the same pass, estimate each target file's token weight (≈ bytes / 4) so
    // the batcher minimizes real token cost, not a raw file count — a big file
    // counts for more than several small ones. A file we can't read (binary,
    // missing) simply has no weight and defaults to 1 in the planner. This is a
    // content-size proxy (stable and always available); it can be refined to the
    // diff size under `--diff` later.
    let mut suppressions: BTreeMap<String, Suppressions> = BTreeMap::new();
    // Without `--diff` the judge reads each file whole, so its text is also kept
    // for the prompt-size bound, which judges a file too large for that in parts
    // of its content.
    let mut file_tokens: BTreeMap<String, usize> = BTreeMap::new();
    let mut contents: BTreeMap<PathBuf, String> = BTreeMap::new();
    for rel in &targets {
        if let Some(text) = files::read_text(&cwd, rel)? {
            let slash = files::to_slash(rel);
            let s = ignore::suppressions(&text, &known);
            if !s.is_empty() {
                suppressions.insert(slash.clone(), s);
            }
            file_tokens.insert(slash, (text.len() / 4).max(1));
            if args.diff.is_none() {
                contents.insert(rel.clone(), text);
            }
        }
    }

    // Rules whose rationale is disabled: llmlint is authoritative, so we drop any
    // rationale a harness returns anyway, keeping `--no-rationales` deterministic
    // regardless of harness behavior.
    let rationale_off: HashSet<String> = resolved
        .iter()
        .filter(|r| !r.rationale)
        .map(|r| r.name.clone())
        .collect();

    // Rules that opted into line attribution: every violation they surface must
    // cite a file+line. The schema makes oneharness re-prompt for it; this set
    // backs the deterministic post-vote backstop below.
    let require_attribution: BTreeSet<String> = resolved
        .iter()
        .filter(|r| r.require_line_attribution)
        .map(|r| r.name.clone())
        .collect();

    let plan_ctx = PlanContext::new(&suppressions).with_weights(&file_tokens);
    let mut the_plan = plan::build(
        &config,
        &master_template,
        DEFAULT_BATCH_SIZE,
        resolved,
        &plan_ctx,
        placeholder.as_ref(),
    );
    // Record the diff-narrowed files on the explanation so `--plan-only`, the `-v`
    // report, JSON, and history all show which files were excluded (and that the
    // lint set is the changed subset, not the whole glob set).
    the_plan.explanation.diff_excluded_files = diff_excluded;

    // Bound every judge prompt to `max_prompt_chars`: a batch whose rendered
    // prompt is over it is split across more calls (each rule still judging each
    // of its files once), and a file over it on its own is judged in parts of its
    // diff, split at hunk or line boundaries. Without `--diff`, a file whose
    // content would take the judge over it is judged in parts of its content,
    // split at line boundaries. A file that still cannot fit (one diff or content
    // line beside the prompt's overhead is over the bound) is never sent —
    // it is an errored result naming the file, its size and the remedy. Done
    // before `--plan-only` so the plan shows the split.
    let max_prompt_chars = config.max_prompt_chars();
    let oversized = promptsize::bound(&mut the_plan, max_prompt_chars, &diffs, &contents, |run| {
        // A run whose template cannot render is kept whole, so the judge call
        // reports the render error as it always has.
        render_system(run, &diffs, &suppressions)
            .map_or(0, |system| prompt_chars(&system, PROMPT_TRIGGER))
    });
    let prompt_errors = oversized_errors(&oversized, max_prompt_chars);

    // `--plan-only`: print how the runs would be batched (agents, batches, dropped
    // files) and stop — no oneharness, no model calls, no history write. The
    // batching-debug view must never cost a judge invocation.
    if args.plan_only {
        print!("{}", the_plan.explanation.to_human());
        return Ok(0);
    }

    // `--oneharness-bin` wins over `config.oneharness.bin`, into which
    // `env::apply_overrides` already folded `LLMLINT_ONEHARNESS_BIN` — so the
    // effective precedence stays CLI > env > config, single-sourced through the
    // config. `Client::new` handles the PATH / sibling fallback when none is set.
    let bin = args
        .oneharness_bin
        .clone()
        .or_else(|| config.oneharness.bin.clone());
    let client = oneharness::Client::new(bin.as_deref());
    // Pre-flight: read-only mode (so the harness never edits target files)
    // requires oneharness >= MIN_VERSION. Check once up front and fail with a
    // clear message rather than letting every judge's `--mode read-only` error.
    let oh_version = client.check_min_version()?;
    // Several oneharness config files are forwarded as layered `--config`s,
    // which only a newer oneharness accepts: refuse up front (naming the found
    // version and the floor) rather than run with the first file alone.
    let oh_config = resolve_oneharness_config(&args, &config);
    oneharness::Client::check_layered_config_version(&oh_version, oh_config.len())?;

    // At `-v`, narrate the plan up front — before any judge runs — so a reader sees
    // what will be linted (the file set, the batching, any diff-excluded files)
    // and then watches it execute, rather than meeting the plan only at the end of
    // the report. Human format only (JSON carries the structured plan itself); a
    // zero-rule run has an empty explanation and prints nothing.
    if args.verbose >= 1 && args.format == OutputFormat::Human && !the_plan.explanation.is_empty() {
        print!("{}", the_plan.explanation.to_human());
        println!();
        let _ = std::io::stdout().flush();
    }

    let timeout = args
        .timeout
        .or(config.oneharness.timeout)
        .unwrap_or(DEFAULT_TIMEOUT);
    let oh_config_ref = oh_config.as_slice();
    let global_model = config.oneharness.model.as_deref();
    let max_parallel = args.max_parallel.unwrap_or(DEFAULT_MAX_PARALLEL).max(1);

    let subject = subject(&diffs, &targets);
    let mut judged = Judged {
        selected: selected
            .iter()
            .map(|rule| RuleName(rule.name.clone()))
            .collect(),
        ..Judged::default()
    };

    // Each rule's verdicts, per judge index: a batch split to fit
    // `max_prompt_chars` answers a rule once per part, and those parts are one
    // judge's vote (merged by `votes`).
    let mut verdicts: BTreeMap<String, BTreeMap<u32, Vec<RuleVerdict>>> = BTreeMap::new();
    let mut run_errors: Vec<String> = prompt_errors;
    // At `-v` we collect each oneharness invocation's exact command + raw result
    // and print them to stderr (the debug view); off by default to avoid the
    // cost of formatting the full command line on every judge.
    let want_trace = args.verbose >= 1;
    let mut traces: Vec<(String, oneharness::RunTrace)> = Vec::new();

    // The live-progress view (rules resolving as their judges return), drawn to
    // stderr for an interactive human. Decide whether to animate from the audience
    // (`--progress` + TTY/CI/agent), then build the view with a real or hidden
    // draw target. It is *always* constructed — hidden when not interactive — so
    // the driving glue below runs on every path (a piped/CI/agent run just draws
    // to nothing, emitting no escape codes). The report on stdout is unaffected.
    let ctx = crate::io::terminal::detect();
    let show_progress = args.format == OutputFormat::Human
        && args
            .progress
            .resolve(ctx.stderr_tty, ctx.is_ci, ctx.is_agent, ctx.color_ok());
    // Rules shown in the view, in a stable (sorted) order: every judged rule plus
    // the ones already resolved without a judge (skipped / statically not
    // relevant), which we finish immediately below.
    let mut view_rules: BTreeSet<String> = BTreeSet::new();
    let mut expected: BTreeMap<String, usize> = BTreeMap::new();
    for run in &the_plan.runs {
        for rs in &run.rules {
            view_rules.insert(rs.name.clone());
            *expected.entry(rs.name.clone()).or_default() += 1;
        }
    }
    view_rules.extend(the_plan.skipped.iter().map(|s| s.rule.clone()));
    view_rules.extend(not_relevant.iter().cloned());
    let view_rules: Vec<String> = view_rules.into_iter().collect();
    let view = ProgressView::new(
        progress_target(show_progress),
        &view_rules,
        the_plan.runs.len(),
        show_progress,
    );
    for skip in &the_plan.skipped {
        let status = match skip.reason {
            SkipReason::NoFiles => LiveStatus::Skipped,
            SkipReason::AllFilesIgnored => LiveStatus::Ignored,
        };
        view.finish_rule(&skip.rule, status);
    }
    for name in &not_relevant {
        view.finish_rule(name, LiveStatus::NotRelevant);
    }

    // Bind Copy references so the per-judge `move` closures capture borrows
    // (which outlive the scope) rather than moving the owned `client`/`cwd`.
    let client_ref = &client;
    let cwd_ref = cwd.as_path();
    let diffs_ref = &diffs;
    let suppressions_ref = &suppressions;
    for wave in the_plan.runs.chunks(max_parallel) {
        // The wave's rules are now in flight — spin their lines.
        for run in wave {
            for rs in &run.rules {
                view.set_running(&rs.name);
            }
        }
        thread::scope(|s| {
            let handles: Vec<_> = wave
                .iter()
                .map(|run| {
                    s.spawn(move || {
                        execute(
                            client_ref,
                            run,
                            cwd_ref,
                            timeout,
                            oh_config_ref,
                            global_model,
                            diffs_ref,
                            suppressions_ref,
                            max_prompt_chars,
                        )
                    })
                })
                .collect();
            for (run, handle) in wave.iter().zip(handles) {
                let (attempts, result) = handle.join().expect("judge thread panicked");
                let asked: Vec<RuleName> =
                    run.rules.iter().map(|r| RuleName(r.name.clone())).collect();
                let calls = attempts.iter().filter_map(|trace| trace.call.clone());
                judged.calls.extend(calls.map(|call| (asked.clone(), call)));
                if let Some(trace) = attempts.into_iter().last().filter(|_| want_trace) {
                    traces.push((judge_label(run), trace));
                }
                view.tick_run();
                match result {
                    Ok(answer) => {
                        run_errors.extend(reply_gap_errors(run, &answer.gaps));
                        for (name, verdict) in answer.verdicts {
                            verdicts
                                .entry(name)
                                .or_default()
                                .entry(run.judge_index)
                                .or_default()
                                .push(verdict);
                        }
                    }
                    Err(e) => run_errors.push(format!("{}: {}", judge_label(run), e)),
                }
                // Resolve each of this run's rules whose judges are now all in:
                // tally with the same `vote::tally` the report uses, so the live
                // ✓/✗ can never disagree with the final verdict. A rule with no
                // usable verdict (all its runs errored) shows an error glyph.
                for rs in &run.rules {
                    let remaining = expected.get_mut(rs.name.as_str());
                    if let Some(remaining) = remaining {
                        *remaining = remaining.saturating_sub(1);
                        if *remaining == 0 {
                            let vs = verdicts.get(rs.name.as_str()).map(votes);
                            let status = match vs {
                                Some(vs) if !vs.is_empty() => {
                                    live_status(&vote::tally(&rs.name, &vs))
                                }
                                _ => LiveStatus::Error,
                            };
                            view.finish_rule(&rs.name, status);
                        }
                    }
                }
            }
        });
    }
    // Clear the whole view from stderr before any report/trace output, so nothing
    // is interleaved with progress fragments.
    view.finish();

    if want_trace {
        print_traces(&traces);
    }

    let mut outcomes: Vec<RuleOutcome> = verdicts
        .iter()
        .map(|(name, by_judge)| vote::tally(name, &votes(by_judge)))
        .collect();
    for (name, by_judge) in &verdicts {
        let answers = votes(by_judge);
        if answers.len() > 1 {
            let found = answers.into_iter().map(|v| v.violations).collect();
            judged.violations.insert(RuleName(name.clone()), found);
        }
    }
    for o in &mut outcomes {
        if rationale_off.contains(&o.name) {
            o.rationale = None;
            for j in &mut o.judges {
                j.rationale = None;
            }
        }
    }
    for skip in &the_plan.skipped {
        let reason = recording::skip_reason(skip.reason);
        judged.unasked.insert(RuleName(skip.rule.clone()), reason);
        outcomes.push(match skip.reason {
            SkipReason::NoFiles => RuleOutcome::skipped(&skip.rule),
            SkipReason::AllFilesIgnored => RuleOutcome::ignored(&skip.rule),
        });
    }
    for name in &not_relevant {
        let reason = documents::SkipReason::NeverRelevant;
        judged.unasked.insert(RuleName(name.clone()), reason);
        outcomes.push(RuleOutcome::not_relevant(name));
    }

    // Backstop the `require_line_attribution` contract: any failing rule that
    // opted in but still surfaced a violation without a file+line is a hard error
    // (the schema already had oneharness re-prompt for it in one batched turn).
    if !require_attribution.is_empty() {
        run_errors.extend(attribution::unlocalized_errors(
            &outcomes,
            &require_attribution,
        ));
    }

    let report = Report::new(outcomes, run_errors)
        .with_plan(the_plan.explanation.clone())
        .with_warnings(warnings);
    Ok(finish(
        &report, &args, &settings, &identity, subject, judged,
    ))
}

/// Record the run (when results logging is on), emit the report, and return the
/// process exit code. Shared by both `run_loaded` return paths so every completed
/// run — including a zero-rule one — is both reported and recorded identically.
///
/// Recording is best-effort: any failure is a stderr warning, never a change to
/// the lint's exit code — a broken history dir must not fail an otherwise-good
/// run. It comes first because the JSON report names the record.
fn finish(
    report: &Report,
    args: &LintArgs,
    settings: &history::Settings,
    identity: &Identity,
    subject: Option<Result<Subject>>,
    judged: Judged,
) -> i32 {
    if args.format == OutputFormat::Human {
        for warning in &report.warnings {
            eprintln!("{}", warning.to_human());
        }
    }
    let recorded = subject.map(|subject| {
        subject.and_then(|subject| recording::keep(settings, identity, subject, judged, report))
    });
    let id = match &recorded {
        Some(Ok(id)) => Some(id),
        _ => None,
    };
    emit(report, args.format, args.verbose, args.color, id);
    match &recorded {
        // The report on stdout stays the clean report/JSON channel; the note goes to
        // stderr, and only for the human format (the JSON report holds the id).
        Some(Ok(id)) if args.format == OutputFormat::Human => {
            eprintln!("{}", results_pointer(id.as_str(), identity.labels));
        }
        Some(Err(e)) => eprintln!("llmlint: warning: could not log run results: {e}"),
        _ => {}
    }
    report.exit_code()
}

/// The stderr pointer to a run's full results. Unlabelled it is exactly
/// ``See full results with `llmlint history <ID>` `` (a caller extracts the id as
/// the text between ``llmlint history `` and the next backtick); a labelled run
/// appends ` (labels: k1=v1, k2=v2)` in sorted key order, outside the backticks
/// so that parse rule still holds.
fn results_pointer(id: &str, labels: &Labels) -> String {
    let pointer = format!("See full results with `llmlint history {id}`");
    if labels.is_empty() {
        pointer
    } else {
        format!("{pointer} (labels: {})", labels.render())
    }
}

/// Reject `--rule`/`--agent` targets that name nothing in the config. Without
/// this a typo (`--rule no_todos` vs `no_todo`) selects zero rules and exits 0 —
/// a false green. A genuinely-empty-but-valid selection (real names that just
/// don't intersect) is allowed through to exit 0 by `select_rules`. `default`
/// is always a valid agent target (it runs rules with no explicit agent).
fn validate_filters(config: &Config, args: &LintArgs) -> Result<()> {
    let mut problems: Vec<String> = Vec::new();

    if !args.rule.is_empty() {
        let known: HashSet<&str> = config.rules.iter().map(|r| r.name.as_str()).collect();
        let mut unknown: Vec<&str> = args
            .rule
            .iter()
            .map(String::as_str)
            .filter(|n| !known.contains(n))
            .collect();
        if !unknown.is_empty() {
            unknown.sort_unstable();
            unknown.dedup();
            let mut available: Vec<&str> = known.into_iter().collect();
            available.sort_unstable();
            problems.push(format!(
                "no rule named {}; available rules: {}",
                unknown.join(", "),
                join_or_none(&available)
            ));
        }
    }

    if let Some(agent) = &args.agent {
        if agent != "default" && !config.agents.contains_key(agent) {
            let mut available: Vec<&str> = config.agents.keys().map(String::as_str).collect();
            if !available.contains(&"default") {
                available.push("default");
            }
            available.sort_unstable();
            problems.push(format!(
                "no agent named {}; available agents: {}",
                agent,
                join_or_none(&available)
            ));
        }
    }

    if problems.is_empty() {
        Ok(())
    } else {
        Err(Error::UnknownFilter(problems.join("; ")))
    }
}

fn join_or_none(names: &[&str]) -> String {
    if names.is_empty() {
        "(none)".to_string()
    } else {
        names.join(", ")
    }
}

/// Reject an explicit `FILES` argument that names no file llmlint can read — the
/// same false green [`validate_filters`] guards against, one layer down. Without
/// this a mistyped path (or a *ref* mistaken for one, `llmlint lint --diff
/// origin/master`) silently shrinks what is judged: rules with their own `files`
/// filter ignore CLI files and keep running on their globs, rules without one
/// resolve to nothing and are skipped, and the run reports a confident pass over
/// a fraction of the ruleset. Checked here — before rule selection, planning, or
/// any judge call — so a bad invocation costs no model tokens.
///
/// Only *unusable as a target file* is an error. A path that resolves but selects
/// nothing (no `--diff` overlap, an `exclude`, a rule scope it falls outside)
/// stays a legitimate empty selection and still exits 0.
///
/// One exemption, under `--diff` only: a tracked file **deleted** from the work
/// tree is gone from disk, yet it is exactly what a `git diff --name-only`
/// wrapper passes and what `restrict_to_changed` already drops. The exemption is
/// held to that case — only an *absent* path can be a deleted file, so a path
/// that is present but unreadable (a directory, a permission fault) is never
/// waved through even when the backend reports changes for it (git answers a
/// directory pathspec with its whole subtree's diff). The backend is asked only
/// about the absent paths, so a well-formed invocation costs no extra work.
fn check_cli_files(
    cwd: &Path,
    cli_files: &[PathBuf],
    args: &LintArgs,
    config: &Config,
) -> Result<()> {
    let mut unresolved = files::unresolved(cwd, cli_files);
    if unresolved.is_empty() {
        return Ok(());
    }
    if let Some(backend) = args.diff {
        let absent: Vec<PathBuf> = unresolved
            .iter()
            .filter(|u| u.missing)
            .map(|u| u.path.clone())
            .collect();
        if !absent.is_empty() {
            let changed = diff::provider(backend, config.diff_base.clone()).diffs(cwd, &absent)?;
            unresolved.retain(|u| !(u.missing && changed.contains_key(&u.path)));
        }
    }
    // One error listing every bad path, in `read_text`'s wording, so `lint` and
    // `check-ignores` say the same thing about the same input — both through the
    // one shared `reject_unresolved`.
    ignores::reject_unresolved(unresolved)
}

fn select_rules<'a>(config: &'a Config, args: &LintArgs) -> Vec<&'a Rule> {
    let rule_filter: Option<HashSet<&str>> = if args.rule.is_empty() {
        None
    } else {
        Some(args.rule.iter().map(String::as_str).collect())
    };
    config
        .rules
        .iter()
        .filter(|r| {
            let agent_ok = args.agent.as_deref().is_none_or(|a| {
                r.agent.as_deref() == Some(a) || (a == "default" && r.agent.is_none())
            });
            let name_ok = rule_filter
                .as_ref()
                .is_none_or(|set| set.contains(r.name.as_str()));
            agent_ok && name_ok
        })
        .collect()
}

/// Overlay the lint CLI's top-level overrides onto the merged config so the CLI
/// wins over the config. Each knob also has a config field and (transitively) a
/// plugin precedence; this is the final, highest-priority layer. `--oneharness-bin`,
/// `--timeout`, `--oneharness-config`, and the file/agent/rule selectors are
/// resolved at their use sites (they fold in env/discovery too) and are not
/// overlaid here.
pub(crate) fn apply_cli_overrides(config: &mut Config, args: &LintArgs) -> Result<()> {
    if let Some(path) = &args.prompt_template {
        let text = std::fs::read_to_string(path)
            .map_err(|e| io_err(format!("reading prompt template {}", path.display()), e))?;
        config.prompt_template = Some(text);
    }
    if let Some(model) = &args.model {
        config.oneharness.model = Some(model.clone());
    }
    if let Some(n) = args.schema_max_retries {
        config.oneharness.schema_max_retries = Some(n);
    }
    if let Some(b) = args.rationales() {
        config.rationales = Some(b);
    }
    if args.diff_base.is_some() {
        config.diff_base = args.diff_base.clone();
    }
    if args.max_prompt_chars.is_some() {
        config.max_prompt_chars = args.max_prompt_chars;
    }
    args.recording.apply(&mut config.history);
    if args.unknown_rule_ignores.is_some() {
        config.unknown_rule_ignores = args.unknown_rule_ignores;
    }
    // `--exclude` layers onto the session-wide `files.exclude` denylist: the CLI
    // adds cwd-rooted globs to skip on top of whatever the config excludes. Like
    // config `files.exclude`, it always wins over includes and never re-includes a
    // path; it flows through the same `global_exclude` file-resolution path.
    config.files.exclude.extend(args.exclude.iter().cloned());
    Ok(())
}

/// Narrow each rule's resolved target list to the files that changed against the
/// `--diff` base, making the effective target set the intersection of the changed
/// files with the configured globs. A file is kept only when it has a non-empty
/// diff (an entry in `diffs`) *and* still exists on disk: an unchanged file has
/// no diff and is dropped without a judge call, and a deleted path has a diff but
/// no file the harness could read, so it is dropped too. A rule left with no
/// files is skipped in planning — an empty intersection means a clean exit 0.
fn restrict_to_changed(
    resolved: &mut [plan::ResolvedRule],
    diffs: &BTreeMap<PathBuf, String>,
    cwd: &Path,
) {
    for rule in resolved.iter_mut() {
        rule.files.retain(|f| is_changed(diffs, cwd, f));
    }
}

/// Each of `all` (the glob-resolved targets) that changed against the effective
/// `diff_base`, with its unified diff. A rename is kept only when no selected
/// rule judges its new path without its old one. Shared with `llmlint rules
/// --diff`, so the paths it lists are exactly the ones a `lint --diff` judges.
pub(crate) fn target_diffs(
    backend: diff::DiffBackend,
    config: &Config,
    cwd: &Path,
    selected: &[&Rule],
    scopes: &BTreeMap<String, Vec<RuleScope>>,
    all: &[PathBuf],
) -> Result<BTreeMap<PathBuf, String>> {
    diff::provider(backend, config.diff_base.clone()).diffs_with_renames(cwd, all, &|old, new| {
        for rule in selected {
            let paths = ignores::resolve_rule_files(
                cwd,
                rule,
                &[old.to_path_buf(), new.to_path_buf()],
                &ignores::scopes_of(scopes, rule, cwd, config),
                &config.files.exclude,
            )?;
            if paths.iter().any(|p| p == new) && !paths.iter().any(|p| p == old) {
                return Ok(false);
            }
        }
        Ok(true)
    })
}

/// Whether a target `file` is kept under `--diff`: it changed against the base
/// (has an entry in `diffs`) and still exists on disk to be read.
pub(crate) fn is_changed(diffs: &BTreeMap<PathBuf, String>, cwd: &Path, file: &Path) -> bool {
    diffs.contains_key(file) && cwd.join(file).exists()
}

/// The oneharness config files to forward, lowest layer first: the merged
/// `oneharness.config` (nested configs and plugins most distant first, with
/// `LLMLINT_ONEHARNESS_CONFIG`'s paths already appended by the env layer), then
/// the `--oneharness-config` flags in order — the command line is the top layer,
/// so it comes last and oneharness lets it win.
pub(crate) fn resolve_oneharness_config(args: &LintArgs, config: &Config) -> Vec<PathBuf> {
    config
        .oneharness
        .config
        .iter()
        .map(PathBuf::from)
        .chain(args.oneharness_config.iter().cloned())
        .collect()
}

/// The draw target for the live view: real stderr when it should show (indicatif
/// still self-hides if stderr isn't a terminal), else a hidden target that draws
/// nothing. Split out so the selection is unit-testable off a real TTY.
fn progress_target(show: bool) -> ProgressDrawTarget {
    if show {
        ProgressDrawTarget::stderr()
    } else {
        ProgressDrawTarget::hidden()
    }
}

/// Map a tallied rule outcome to the live view's status glyph.
fn live_status(o: &RuleOutcome) -> LiveStatus {
    match o.outcome {
        Outcome::Pass => LiveStatus::Pass,
        Outcome::Fail => LiveStatus::Fail,
        Outcome::Skipped => LiveStatus::Skipped,
        Outcome::Ignored => LiveStatus::Ignored,
        Outcome::NotRelevant => LiveStatus::NotRelevant,
    }
}

/// A stable per-judge label used for both error messages and the `-v` debug
/// trace headers: `agent <name> judge <i> [<rule>, ...]`.
fn judge_label(run: &JudgeRun) -> String {
    format!(
        "agent {} judge {} [{}]",
        run.agent,
        run.judge_index,
        run.rules
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// One vote per judge index: the verdicts a rule received from each judge's calls,
/// its parts merged when its batch was split to fit `max_prompt_chars`.
fn votes(by_judge: &BTreeMap<u32, Vec<RuleVerdict>>) -> Vec<RuleVerdict> {
    by_judge
        .values()
        .filter_map(|parts| RuleVerdict::merge_parts(parts.clone()))
        .collect()
}

// llmlint: ignore-block[cli_output_contract] these build per-rule errored *results* of the lint report, the same `ERROR` lines and JSON `errors` entries every existing errored judge result already is (Report::to_human / to_json, both on stdout as the report); they are not diagnostics about the process, which still go to stderr, and moving them would split one report across two streams and change every existing errored result, which this change may not do
/// The errored results for the files whose own prompt is over `max_prompt_chars`
/// — one per agent and file (a file over the bound for several judge indices is
/// named once, at its largest size), each naming the file, its prompt size, the
/// bound, the rules left unable to judge it, and the remedy.
fn oversized_errors(oversized: &[promptsize::Oversized], max: usize) -> Vec<String> {
    let mut by_file: BTreeMap<(&str, &str), (usize, BTreeSet<&str>)> = BTreeMap::new();
    for o in oversized {
        let entry = by_file
            .entry((o.agent.as_str(), o.file.file.as_str()))
            .or_default();
        entry.0 = entry.0.max(o.file.prompt_chars);
        entry.1.extend(o.file.rules.iter().map(String::as_str));
    }
    by_file
        .into_iter()
        .map(|((agent, file), (chars, rules))| {
            format!(
                "agent {agent}: file {file}: its judge prompt is {chars} characters, over the \
                 max_prompt_chars bound of {max}, so it was not sent and rules {} did not judge \
                 it. Exclude the file if it is generated (files.exclude or --exclude), split the \
                 change, or raise max_prompt_chars (--max-prompt-chars)",
                rules.into_iter().collect::<Vec<_>>().join(", ")
            )
        })
        .collect()
}

/// The errored results for a judge reply that did not answer exactly its batch:
/// one per selected rule it left without a verdict, and one per name it answered
/// that the call never selected (already dropped, so it counts toward nothing).
/// Each is a run error, so the run exits 2 — a reply missing a rule can never
/// read as that rule passing.
fn reply_gap_errors(run: &JudgeRun, gaps: &applicability::ReplyGaps) -> Vec<String> {
    let label = judge_label(run);
    let missing = gaps
        .unanswered
        .iter()
        .map(|name| format!("{label}: rule {name}: the judge returned no verdict for it"));
    let stray = gaps.unselected.iter().map(|name| {
        format!(
            "{label}: the judge returned a verdict for rule {name}, which this judge call \
             did not select; it is not counted"
        )
    });
    missing.chain(stray).collect()
}
// llmlint: ignore-end[cli_output_contract]

/// Print the oneharness debug view (exact command + raw result per judge) to
/// stderr, keeping the parseable report on stdout. Shown at `-v`.
fn print_traces(traces: &[(String, oneharness::RunTrace)]) {
    for (label, trace) in traces {
        eprintln!("\n# oneharness: {label}");
        eprintln!("$ {}", trace.command);
        if let Some(code) = trace.exit_code {
            eprintln!("exit: {code}");
        }
        let stdout = trace.stdout.trim();
        if !stdout.is_empty() {
            eprintln!("result:\n{stdout}");
        }
        let stderr = trace.stderr.trim();
        if !stderr.is_empty() {
            eprintln!("stderr:\n{stderr}");
        }
    }
}

/// One judge call's cleaned reply: the verdicts for the rules it selected, and how
/// the reply fell short of exactly that set (see [`reply_gap_errors`]).
struct JudgeAnswer {
    verdicts: BTreeMap<String, RuleVerdict>,
    gaps: applicability::ReplyGaps,
}

/// The size of one judge prompt in characters: the rendered system prompt plus
/// the user prompt sent with it — what `max_prompt_chars` bounds.
fn prompt_chars(system: &str, prompt: &str) -> usize {
    system.chars().count() + prompt.chars().count()
}

/// Render one run's system prompt: the template over its rules and files, with
/// each changed file's diff inlined (trimmed of change runs every applicable rule
/// ignores). Shared by the prompt-size bound and the judge call, so the split is
/// decided against exactly the prompt that is sent.
fn render_system(
    run: &JudgeRun,
    diffs: &BTreeMap<PathBuf, String>,
    suppressions: &BTreeMap<String, Suppressions>,
) -> Result<String> {
    let files_str: Vec<String> = run.files.iter().map(|p| files::to_slash(p)).collect();
    // Per-file diffs for this run's files, in the same order as `files_str`. Only
    // files that actually changed appear in `diffs`, so unchanged ones are skipped
    // here; the slice is empty when `--diff` wasn't passed. Each diff is trimmed to
    // what the judge still needs to see: a change run whose every added line is
    // ignored (line/block directives) for *every* rule that still applies to the
    // file is replaced with an honest one-line marker (`diffmodel`), so the prompt
    // never carries — nor pays tokens for — changes no applicable rule will judge.
    // A run carrying one part of its one file's diff shows that part in place of
    // the whole diff; the part is a valid diff, so it is trimmed the same way.
    let file_diffs: Vec<template::FileDiff> = run
        .files
        .iter()
        .filter_map(|p| {
            let (diff, part) = match &run.diff_part {
                Some(dp) => (&dp.diff, Some(dp.part)),
                None => (diffs.get(p)?, None),
            };
            let slash = files::to_slash(p);
            // Rules in this batch that still apply to this file (its effective
            // scope). A change run is omittable only if ignored for all of them.
            let applying: Vec<&str> = run
                .rules
                .iter()
                .filter(|r| r.files.iter().any(|f| f == &slash))
                .map(|r| r.name.as_str())
                .collect();
            let supp = suppressions.get(&slash);
            let model = diffmodel::FileDiff::parse(diff);
            let omit = |cr: &diffmodel::ChangeRun| {
                // Never omit a pure deletion (no new-file line to match), and never
                // omit when no rule applies (nothing to justify dropping it).
                if cr.added_lines.is_empty() || applying.is_empty() {
                    return false;
                }
                let Some(supp) = supp else { return false };
                applying.iter().all(|rule| {
                    cr.added_lines
                        .iter()
                        .all(|&ln| supp.covers(rule, Some(ln as u64)))
                })
            };
            Some(template::FileDiff {
                file: slash,
                diff: model.render_filtered(omit),
                part,
            })
        })
        .collect();
    // Show the rationale guidance when any rule in this batch wants a rationale,
    // and the relevance guidance when any rule is conditional on relevance.
    let want_rationale = run.rules.iter().any(|r| r.rationale);
    let want_relevance = run.rules.iter().any(|r| r.relevance.is_some());
    let want_line_attribution = run.rules.iter().any(|r| r.require_line_attribution);
    let system = template::render(
        &run.template,
        &run.rules,
        &files_str,
        &file_diffs,
        want_rationale,
        want_relevance,
        want_line_attribution,
    )?;
    // A run carrying one part of its one file's content gets that part's lines
    // and scope from llmlint itself, whatever the template renders.
    Ok(match (&run.content_part, files_str.first()) {
        (Some(cp), Some(file)) => system + &template::content_part_section(file, cp.part, &cp.text),
        _ => system,
    })
}

// Each argument is a distinct piece of one judge call's context (the client, the
// planned run, where/how long to run it, the oneharness config layers, the model,
// tracing, the diffs + suppressions trimming its prompt, and the prompt-size
// bound); a struct used only for this one call would add a type, not clarity.
#[allow(clippy::too_many_arguments)]
fn execute(
    client: &oneharness::Client,
    run: &JudgeRun,
    cwd: &Path,
    timeout: u64,
    oh_config: &[PathBuf],
    global_model: Option<&str>,
    diffs: &BTreeMap<PathBuf, String>,
    suppressions: &BTreeMap<String, Suppressions>,
    max_prompt_chars: usize,
) -> (Vec<oneharness::RunTrace>, Result<JudgeAnswer>) {
    let files_str: Vec<String> = run.files.iter().map(|p| files::to_slash(p)).collect();
    let system = match render_system(run, diffs, suppressions) {
        Ok(s) => s,
        // A render failure happens before any oneharness call, so there is no
        // command to trace.
        Err(e) => return (Vec::new(), Err(e)),
    };
    let specs: Vec<schema::SchemaRule> = run
        .rules
        .iter()
        .map(|r| schema::SchemaRule {
            name: r.name.as_str(),
            rationale: r.rationale,
            relevance: r.relevance.is_some(),
            require_line_attribution: r.require_line_attribution,
        })
        .collect();
    let schema = schema::build(&specs, run.rationale_placeholder.as_ref());

    // Per-rule scope (which files each rule covers) + the per-file applicability
    // shown to the judge — reused to validate the verdict and to phrase a rework.
    let pairs: Vec<(String, Vec<String>)> = run
        .rules
        .iter()
        .map(|r| (r.name.clone(), r.files.clone()))
        .collect();
    let scope = applicability::scope_map(&pairs);
    let file_rules = applicability::per_file(&pairs, &files_str);

    // One judge call, plus up to MAX_REWORKS corrective rounds: if the verdict
    // pins a violation to a file outside that rule's scope (a "wrong rule in
    // wrong file"), re-ask with the exact per-file rule lists before falling back
    // to deterministic cleanup.
    let mut prompt = PROMPT_TRIGGER.to_string();
    let mut attempts = Vec::new();
    let mut verdicts;
    let mut attempt = 0;
    loop {
        let req = oneharness::RunRequest {
            harness: run.harness.as_deref(),
            model: run.model.as_deref().or(global_model),
            system: &system,
            prompt: &prompt,
            schema: &schema,
            schema_max_retries: run.schema_max_retries,
            cwd,
            timeout_secs: timeout,
            oneharness_config: oh_config,
            no_config: false,
        };
        let (trace, result) = client.run_with_trace(&req);
        attempts.push(trace);
        verdicts = match result {
            Ok(v) => v,
            Err(e) => return (attempts, Err(e)),
        };
        let problems = applicability::scope_problems(&scope, &verdicts);
        if problems.is_empty() || attempt >= MAX_REWORKS {
            break;
        }
        let rework = applicability::rework_prompt(&problems, &file_rules);
        // The rework is a prompt too: when it would push this call over the
        // bound, skip it and let the deterministic cleanup below drop the
        // wrong-file violations instead.
        if prompt_chars(&system, &rework) > max_prompt_chars {
            break;
        }
        prompt = rework;
        attempt += 1;
    }

    // Deterministic cleanup, applied whether or not a rework ran: drop any
    // remaining wrong-file violation and any an inline ignore covers, flipping a
    // fail to a pass when that removes its entire basis.
    let empty_scope = BTreeSet::new();
    for (name, verdict) in verdicts.iter_mut() {
        let rule_scope = scope.get(name.as_str()).unwrap_or(&empty_scope);
        applicability::clean_verdict(verdict, rule_scope, |file, line| {
            suppressions.get(file).is_some_and(|s| s.covers(name, line))
        });
    }
    // Hold the reply to exactly the rules this call selected: a name it was never
    // asked about is dropped (and reported), and a selected rule it left
    // unanswered is reported, so neither can pass silently.
    let selected: Vec<&str> = run.rules.iter().map(|r| r.name.as_str()).collect();
    let gaps = applicability::hold_reply_to_batch(&selected, &mut verdicts);
    (attempts, Ok(JudgeAnswer { verdicts, gaps }))
}

fn emit(
    report: &Report,
    format: OutputFormat,
    verbosity: u8,
    color: ColorChoice,
    history_id: Option<&RunId>,
) {
    match format {
        OutputFormat::Human => {
            // Resolve `--color` against the live stdout: `auto` colors only an
            // interactive terminal with `NO_COLOR`/`TERM=dumb` unset that is not an
            // AI agent (captured ANSI is unreliable there). The decision is made
            // here (the I/O boundary) and handed to the pure formatter as a bool.
            let ctx = crate::io::terminal::detect();
            let on = color.resolve(std::io::stdout().is_terminal(), ctx.no_color, ctx.is_agent);
            // Write through anstream's `AutoStream` so the ANSI we emit renders
            // everywhere, not just on Unix. On a *legacy* Windows console (no
            // virtual-terminal processing) raw ANSI prints as `←[31m` garbage;
            // `AutoStream` enables VT when it can and otherwise translates the SGR
            // codes into Win32 console attribute calls (`anstyle-wincon`). The
            // `--color` decision already lives in `on`, so feed the stream a
            // concrete choice rather than letting it re-detect: `Always` when
            // color is on (never second-guess `--color always`), `Never`
            // otherwise — a no-op strip over already-plain text that keeps the
            // sink uniform. On a pipe/redirect (no console) `Always` still emits
            // plain ANSI on every OS, so `--color always` and the screenshot/e2e
            // byte assertions stay byte-identical.
            let choice = if on {
                anstream::ColorChoice::Always
            } else {
                anstream::ColorChoice::Never
            };
            let mut out = anstream::AutoStream::new(std::io::stdout().lock(), choice);
            let _ = write!(out, "{}", report.to_human(verbosity, on));
            let _ = out.flush();
        }
        OutputFormat::Json => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report.to_output_json(history_id))
                    .unwrap_or_default()
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::config::Agent;

    fn rule(name: &str, agent: Option<&str>) -> Rule {
        Rule {
            name: name.into(),
            description: "true when ok; false otherwise.".into(),
            r#override: false,
            agent: agent.map(Into::into),
            judges: None,
            files: None,
            rationale: None,
            relevance: None,
            require_line_attribution: None,
            metadata: None,
        }
    }

    fn config_with(rules: Vec<Rule>, agents: &[&str]) -> Config {
        let mut c = Config {
            rules,
            ..Default::default()
        };
        for a in agents {
            c.agents.insert((*a).into(), Agent::default());
        }
        c
    }

    fn args(rules: &[&str], agent: Option<&str>) -> LintArgs {
        LintArgs {
            rule: rules.iter().map(|s| (*s).to_string()).collect(),
            agent: agent.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn no_filters_is_ok() {
        let cfg = config_with(vec![rule("a_rule", None)], &[]);
        assert!(validate_filters(&cfg, &args(&[], None)).is_ok());
    }

    #[test]
    fn progress_target_hidden_when_not_showing() {
        // The suppressed path is always a hidden target (draws nothing).
        assert!(progress_target(false).is_hidden());
        // The showing path builds a real stderr target; under the test runner
        // stderr isn't a TTY, so indicatif still resolves it to hidden — the point
        // is the construction line runs. (A real terminal makes it visible.)
        let _ = progress_target(true);
    }

    #[test]
    fn live_status_maps_every_outcome() {
        let outcome = |o: Outcome| RuleOutcome {
            name: "r".into(),
            rationale: None,
            outcome: o,
            votes_total: 1,
            votes_hold: 0,
            judges: vec![],
            violations: vec![],
        };
        assert!(matches!(
            live_status(&outcome(Outcome::Pass)),
            LiveStatus::Pass
        ));
        assert!(matches!(
            live_status(&outcome(Outcome::Fail)),
            LiveStatus::Fail
        ));
        assert!(matches!(
            live_status(&outcome(Outcome::Skipped)),
            LiveStatus::Skipped
        ));
        assert!(matches!(
            live_status(&outcome(Outcome::NotRelevant)),
            LiveStatus::NotRelevant
        ));
    }

    #[test]
    fn known_rule_and_agent_are_ok() {
        let cfg = config_with(vec![rule("a_rule", Some("special"))], &["special"]);
        assert!(validate_filters(&cfg, &args(&["a_rule"], Some("special"))).is_ok());
    }

    #[test]
    fn default_agent_is_always_valid() {
        let cfg = config_with(vec![rule("a_rule", None)], &[]);
        assert!(validate_filters(&cfg, &args(&[], Some("default"))).is_ok());
    }

    #[test]
    fn unknown_rule_lists_available_sorted() {
        let cfg = config_with(vec![rule("beta", None), rule("alpha", None)], &[]);
        let err = validate_filters(&cfg, &args(&["typo", "alpha"], None)).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("no rule named typo"), "got: {msg}");
        assert!(msg.contains("available rules: alpha, beta"), "got: {msg}");
    }

    #[test]
    fn unknown_agent_lists_available_with_default() {
        let cfg = config_with(vec![rule("a_rule", Some("special"))], &["special"]);
        let err = validate_filters(&cfg, &args(&[], Some("ghost"))).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("no agent named ghost"), "got: {msg}");
        assert!(
            msg.contains("available agents: default, special"),
            "got: {msg}"
        );
    }

    #[test]
    fn unknown_rule_with_no_rules_says_none() {
        let cfg = config_with(vec![], &[]);
        let err = validate_filters(&cfg, &args(&["x"], None)).unwrap_err();
        assert!(err.to_string().contains("available rules: (none)"));
    }

    #[test]
    fn cli_overrides_win_over_config() {
        let mut cfg = Config {
            rationales: Some(true),
            ..Default::default()
        };
        cfg.oneharness.model = Some("config-model".into());
        let args = LintArgs {
            model: Some("cli-model".into()),
            schema_max_retries: Some(5),
            no_rationales: true,
            ..Default::default()
        };
        apply_cli_overrides(&mut cfg, &args).unwrap();
        assert_eq!(cfg.oneharness.model.as_deref(), Some("cli-model"));
        assert_eq!(cfg.oneharness.schema_max_retries, Some(5));
        assert_eq!(cfg.rationales, Some(false));
        assert!(!cfg.rationales_default());
    }

    #[test]
    fn no_rationale_flags_leaves_config_untouched() {
        let mut cfg = Config {
            rationales: Some(false),
            ..Default::default()
        };
        apply_cli_overrides(&mut cfg, &LintArgs::default()).unwrap();
        // No --model/--schema-max-retries/--rationales: config value survives.
        assert_eq!(cfg.rationales, Some(false));
    }

    #[test]
    fn restrict_to_changed_keeps_only_changed_existing_files() {
        use tempfile::tempdir;
        let dir = tempdir().unwrap();
        let cwd = dir.path();
        // a.rs changed and on disk -> kept; b.rs unchanged (no diff) -> dropped;
        // gone.rs changed but deleted (diff present, no file) -> dropped.
        std::fs::write(cwd.join("a.rs"), "fn a() {}\n").unwrap();
        std::fs::write(cwd.join("b.rs"), "fn b() {}\n").unwrap();
        let mut resolved = vec![plan::ResolvedRule {
            name: "r".into(),
            description: "d".into(),
            judges: 1,
            agent: "default".into(),
            files: vec![
                PathBuf::from("a.rs"),
                PathBuf::from("b.rs"),
                PathBuf::from("gone.rs"),
            ],
            rationale: true,
            relevance: None,
            require_line_attribution: false,
        }];
        let mut diffs: BTreeMap<PathBuf, String> = BTreeMap::new();
        diffs.insert(PathBuf::from("a.rs"), "diff a".into());
        diffs.insert(PathBuf::from("gone.rs"), "diff gone".into());
        restrict_to_changed(&mut resolved, &diffs, cwd);
        assert_eq!(resolved[0].files, vec![PathBuf::from("a.rs")]);
    }

    #[test]
    fn restrict_to_changed_empties_a_rule_with_no_changed_files() {
        // No file changed -> the rule's target set is emptied, so planning skips
        // it (a clean, model-free exit).
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "fn a() {}\n").unwrap();
        let mut resolved = vec![plan::ResolvedRule {
            name: "r".into(),
            description: "d".into(),
            judges: 1,
            agent: "default".into(),
            files: vec![PathBuf::from("a.rs")],
            rationale: true,
            relevance: None,
            require_line_attribution: false,
        }];
        restrict_to_changed(&mut resolved, &BTreeMap::new(), dir.path());
        assert!(resolved[0].files.is_empty());
    }

    #[test]
    fn both_unknown_rule_and_agent_are_reported() {
        let cfg = config_with(vec![rule("a_rule", None)], &[]);
        let err = validate_filters(&cfg, &args(&["nope"], Some("ghost"))).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("no rule named nope"), "got: {msg}");
        assert!(msg.contains("no agent named ghost"), "got: {msg}");
    }
}
