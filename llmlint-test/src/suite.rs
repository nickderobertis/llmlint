//! The commands over a suite: `check` and `run` (every selected case through
//! validate, snapshot, place, apply, and for `run` llmlint and the judge), and
//! `register`. Every case is validated and laid out before any is run, so every
//! refusal comes before any model turn.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Instant, SystemTime};

use onevcs::history::{Commit, Snapshot};

use crate::carry::{self, CarrySet};
use crate::cases::{self, Ask, Case, Loaded, Verdict};
use crate::error::{Error, Result};
use crate::examples;
use crate::history::lint_runs::locate_llmlint;
use crate::history::recording::{Ran, Recorder};
use crate::judge;
use crate::llmlint::{LintOutcome, LintReport, Llmlint, ReportWarning, RuleResult, Today};
use crate::locate::Located;
use crate::names::{
    self, CaseName, CommitId, ExpectationId, Glob, NonBlank, PullRequest, RuleName, WarningKey,
};
use crate::patch::Spot;
use crate::place::{self, Plan, ResolvedInstructions};
use crate::repo::Repo;
use crate::report::{
    CaseReport, Cited, Ending, ExpectationReport, Mode, Outcome, ShownPath, SuiteReport, Timings,
    Warning,
};
use crate::settings::{self, Settings, SuiteRetention, DEFAULT_FILE};
use crate::validate::{self, Asker, PullRequests, Refusal, RefusalKind};

/// The default case file `register` appends to, relative to the settings
/// file's directory.
pub const DEFAULT_CASE_FILE: &str = "llmlint-tests/cases.yaml";

/// What every command starts from: the working directory and the settings
/// resolved through every layer.
#[derive(Debug, Clone)]
pub struct Context {
    /// The working directory, inside the repository the cases register.
    pub cwd: PathBuf,
    /// The settings.
    pub settings: Settings,
    /// The directory the `cases` globs are relative to.
    pub cases_root: PathBuf,
}

impl Context {
    /// Resolve the settings for `cwd`: `config` names the settings file
    /// (else `llmlint-test.yaml` in `cwd` when present), `env` reads the
    /// environment, `set` the CLI's or SDK's assignments.
    pub fn load(
        cwd: &Path,
        config: Option<&Path>,
        env: &dyn Fn(&str) -> Option<String>,
        set: &[String],
    ) -> Result<Context> {
        let cwd = std::path::absolute(cwd)
            .map_err(|e| Error::io(crate::error::IoAction::Resolve, cwd, e))?;
        if !cwd.is_dir() {
            return Err(Error::Usage(format!(
                "the working directory {} is not a directory",
                cwd.display()
            )));
        }
        // Every path the run names is the directory's physical one, as the
        // process's own working directory always is: a cwd reached through a
        // symlink (macOS's `/var` is one) names the repository the same way
        // from the SDK as from the CLI. `dunce` keeps a Windows path in the
        // form `current_dir` gives, never the `\\?\` one.
        let cwd = dunce::canonicalize(&cwd)
            .map_err(|e| Error::io(crate::error::IoAction::Resolve, &cwd, e))?;
        let file = match config {
            Some(path) => {
                let path = cwd.join(path);
                if !path.is_file() {
                    return Err(Error::File {
                        path,
                        reason: "no such settings file".to_string(),
                    });
                }
                Some(path)
            }
            None => Some(cwd.join(DEFAULT_FILE)).filter(|path| path.is_file()),
        };
        let user_level = settings::user_level_file();
        let files: Vec<&Path> = [&user_level, &file]
            .into_iter()
            .filter_map(Option::as_deref)
            .collect();
        let settings = settings::resolve(&files, env, set)?;
        let cases_root = file
            .as_deref()
            .and_then(Path::parent)
            .map_or_else(|| cwd.clone(), Path::to_path_buf);
        Ok(Context {
            cwd,
            settings,
            cases_root,
        })
    }
}

/// The cases `filters` select (each a case name or a glob over names); every
/// filter must select one.
pub(crate) fn select(loaded: Vec<Loaded>, filters: &[String]) -> Result<Vec<Loaded>> {
    if filters.is_empty() {
        return Ok(loaded);
    }
    let mut matchers = Vec::new();
    for filter in filters {
        // Parsed and built as every other glob is, so one past the matcher's
        // size limit is a usage error, never a panic.
        let matcher = names::Glob::try_from(filter.as_str())
            .and_then(|glob| names::glob_set([&glob]))
            .map_err(|e| Error::Usage(format!("case filter {filter:?}: {e}")))?;
        matchers.push((filter, matcher));
    }
    for (filter, matcher) in &matchers {
        if !loaded.iter().any(|l| matcher.is_match(&*l.case.name)) {
            let names: Vec<&str> = loaded.iter().map(|l| &*l.case.name).collect();
            return Err(Error::Usage(format!(
                "case filter {filter:?} selects no case; the suite's cases are: {}",
                if names.is_empty() {
                    "none".to_string()
                } else {
                    names.join(", ")
                }
            )));
        }
    }
    Ok(loaded
        .into_iter()
        .filter(|l| matchers.iter().any(|(_, m)| m.is_match(&*l.case.name)))
        .collect())
}

/// What every case of one command shares.
struct Shared<'a> {
    ctx: &'a Context,
    repo: Repo,
    pull_requests: PullRequests,
    llmlint: Llmlint,
    /// The judge's oneharness, located when a selected case may need the judge.
    oneharness: Option<Located>,
    today: Today,
    carry: CarrySet,
    mode: Mode,
    /// What keeps the suite run, when it is kept.
    recorder: Option<Recorder>,
}

/// Run `check` or `run` over the cases `filters` select.
pub fn run_suite(
    ctx: &Context,
    mode: Mode,
    filters: &[String],
    deny_warnings: bool,
) -> Result<SuiteReport> {
    let began = SystemTime::now();
    let started = Instant::now();
    let repo = Repo::open(&ctx.cwd)?;
    let loaded = select(
        cases::discover(&ctx.cases_root, &ctx.settings.cases)?,
        filters,
    )?;
    let (llmlint, oneharness) = locate_programs(ctx, &loaded, &repo.root)?;
    let today = llmlint.today(&repo.root)?;
    let carry = carry::resolve(&repo.root, &ctx.settings.instructions.names, &today)?;
    let pull_requests = PullRequests::gather(
        &repo,
        loaded
            .iter()
            .filter_map(|l| Some((l.case.pull_request?, &*l.case.commit))),
    )?;
    let workers = ctx.settings.max_parallel.get();
    prefetch_history(&repo, &pull_requests, &loaded, workers)?;
    let mut warnings = Vec::new();
    let keeps = ctx.settings.history.enabled == SuiteRetention::Kept;
    let recorder = if mode == Mode::Run && keeps {
        Recorder::begin(&ctx.settings, &ctx.cwd, &repo.root, &llmlint, began)
            .map_err(|error| warnings.push(format!("this suite run is not kept: {error}")))
            .ok()
    } else {
        None
    };
    let shared = Shared {
        ctx,
        repo,
        pull_requests,
        llmlint,
        oneharness,
        today,
        carry,
        mode,
        recorder,
    };
    let setup_seconds = started.elapsed().as_secs_f64();

    let prepared = in_parallel(workers, &loaded, |case| prepare(&shared, case));
    let cases: Vec<_> = loaded.iter().zip(prepared).collect();
    let reports = in_parallel(workers, &cases, |(loaded, prepared)| {
        execute(&shared, &loaded.case, prepared)
    })
    .into_iter()
    .collect::<Result<Vec<_>>>();
    let Shared {
        repo,
        llmlint,
        recorder,
        ..
    } = shared;
    let (reports, history_id) = match (reports, recorder) {
        (Ok(reports), None) => (reports, None),
        (Ok(reports), Some(recorder)) => {
            let ran: Vec<Ran> = cases
                .iter()
                .zip(&reports)
                .map(|((loaded, prepared), report)| ran(&repo, &loaded.case, prepared, report))
                .collect();
            let kept = recorder.finish(&ran);
            warnings.extend(kept.warnings);
            (reports, kept.id)
        }
        (Err(error), recorder) => {
            if let Some(recorder) = recorder {
                recorder.abandon();
            }
            return Err(error);
        }
    };
    let report = SuiteReport::new(
        mode,
        llmlint.version.clone(),
        reports,
        deny_warnings,
        setup_seconds,
        started.elapsed().as_secs_f64(),
    );
    Ok(SuiteReport {
        history_id,
        history_warnings: warnings,
        ..report
    })
}

/// What a case is recorded from.
fn ran<'a>(repo: &Repo, case: &'a Case, prepared: &Prepared, report: &'a CaseReport) -> Ran<'a> {
    let commit = prepared.work.as_ref().map(|work| &work.commit);
    let subject = commit.map(|commit| commit.summary.clone());
    Ran {
        case,
        report,
        subject: subject.filter(|s| !s.trim().is_empty()),
        // Read already, to lay the case out.
        files: commit
            .and_then(|commit| examples::files(repo, commit).ok())
            .unwrap_or_default(),
    }
}

/// `work` over every item, at most `workers` at a time, the results in the
/// items' order.
pub(crate) fn in_parallel<T: Sync, R: Send>(
    workers: usize,
    items: &[T],
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let slots: Vec<Mutex<Option<R>>> = items.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers.min(items.len()).max(1) {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::SeqCst);
                let Some(item) = items.get(index) else { break };
                let result = work(item);
                *slots[index].lock().expect("lock") = Some(result);
            });
        }
    });
    slots
        .into_iter()
        .map(|slot| slot.into_inner().expect("lock").expect("every item ran"))
        .collect()
}

/// Find and probe llmlint, and find the oneharness the judge runs when a
/// selected case may need it (for a rationale, or a place a passing rule is
/// about): each the binary its setting names,
/// else the first on PATH, else the one beside llmlint-test. A missing one
/// stops the command, naming it and how to install it. llmlint runs
/// oneharness itself, so a oneharness found only beside llmlint-test is put
/// on the PATH llmlint runs with.
fn locate_programs(
    ctx: &Context,
    loaded: &[Loaded],
    root: &Path,
) -> Result<(Llmlint, Option<Located>)> {
    let (bin, path, oneharness) = locate_llmlint(&ctx.settings)?;
    let may_judge = loaded.iter().any(|l| {
        l.case
            .expect
            .iter()
            .any(|e| matches!(e.ask, Ask::Rationale(_) | Ask::At(_)))
    });
    let oneharness = if may_judge {
        Some(oneharness?)
    } else {
        oneharness.ok()
    };
    Ok((Llmlint::probe(&bin.program, path, root)?, oneharness))
}

/// Read, in parallel, the changes of every first-parent commit any case
/// follows moves through (HEAD back to its commit), so the cases share them.
/// A case whose commit is refused, or cannot be read, walks nothing: its own
/// validation reports why.
fn prefetch_history(
    repo: &Repo,
    pull_requests: &PullRequests,
    loaded: &[Loaded],
    workers: usize,
) -> Result<()> {
    let mut seen = BTreeSet::new();
    let mut walk: Vec<Commit> = Vec::new();
    for Loaded { case, .. } in loaded {
        let Ok(Ok(commit)) = validate::check_case(repo, pull_requests, case) else {
            continue;
        };
        for step in repo.first_parents_since(&commit.id)? {
            if seen.insert(step.id.0.clone()) {
                walk.push(step);
            }
        }
    }
    repo.prefetch_changes(&walk, workers);
    Ok(())
}

/// The instruction settings for one case: the settings', with the case's
/// map entries over them and its ignore globs beside them.
fn case_instructions(settings: &Settings, case: &Case) -> Result<ResolvedInstructions> {
    let mut map = settings.instructions.map.clone();
    map.extend(case.instructions.map.clone());
    let globs: Vec<&Glob> = settings
        .instructions
        .ignore
        .iter()
        .chain(&case.instructions.ignore)
        .collect();
    let ignore = if globs.is_empty() {
        None
    } else {
        // The settings' globs and the case's are built into one matcher here,
        // which can fail though each built alone.
        Some(
            crate::names::glob_set(globs).map_err(|reason| Error::Setting {
                setting: "instructions.ignore".to_string(),
                reason: format!("with case {}'s instructions.ignore, {reason}", case.name),
            })?,
        )
    };
    Ok(ResolvedInstructions {
        names: settings.instructions.names.clone(),
        map,
        ignore,
    })
}

/// The refusals decided from today's configs before any model turn: an
/// expectation naming an undeclared rule, or one only a rationale can decide
/// on a rule whose rationales are off.
fn expectation_refusal(shared: &Shared, case: &Case) -> Option<Refusal> {
    let run_setting = shared
        .ctx
        .settings
        .args_rationales()
        .or(shared.today.rationales)
        .unwrap_or(true);
    for expectation in &case.expect {
        let Some(own) = shared.today.rules.get(&*expectation.rule) else {
            return Some(validate::unknown_rule(&case.name, &expectation.rule));
        };
        let needs = match expectation.ask {
            Ask::Rationale(_) => validate::NeedsRationale::Rationale,
            Ask::At(_) if expects_pass(case, &expectation.rule) => {
                validate::NeedsRationale::PassingPlace
            }
            _ => continue,
        };
        if !own.unwrap_or(run_setting) {
            let by = if *own == Some(false) {
                validate::RationalesOffBy::Rule
            } else {
                validate::RationalesOffBy::Run
            };
            return Some(validate::rationales_off(
                &case.name,
                &expectation.rule,
                needs,
                by,
            ));
        }
    }
    None
}

fn expects_pass(case: &Case, rule: &RuleName) -> bool {
    case.expect
        .iter()
        .any(|e| e.rule == *rule && e.ask == Ask::Result(Verdict::Pass))
}

/// Find the place of every `at` in the commit's change, by its expectation's
/// index, giving each its report. One the change does not hold refuses the case.
fn find_places(
    repo: &Repo,
    case: &Case,
    commit: &Commit,
    report: &mut CaseReport,
) -> Result<BTreeMap<usize, Spot>> {
    let mut spots = BTreeMap::new();
    if !case.expect.iter().any(|e| matches!(e.ask, Ask::At(_))) {
        return Ok(spots);
    }
    let patch = repo.commit_patch(commit)?;
    for (index, expectation) in case.expect.iter().enumerate() {
        let Ask::At(at) = &expectation.ask else {
            continue;
        };
        let spot = patch.find(at).map_err(|why| {
            Error::Refused(validate::place_not_in_change(
                &case.name,
                &expectation.rule,
                at,
                &why,
            ))
        })?;
        report.expectations[index].place = Some(spot.place.clone());
        spots.insert(index, spot);
    }
    Ok(spots)
}

/// A case before anything is run: validated and laid out, or ended by what
/// stopped that.
struct Prepared {
    /// Its report so far: the final one when there is no `work`.
    report: CaseReport,
    work: Option<Work>,
}

/// What running a case needs.
struct Work {
    commit: Commit,
    /// Where each `at` points, by its expectation's index.
    spots: BTreeMap<usize, Spot>,
    rules: ResolvedInstructions,
    plan: Plan,
}

/// Validate a case and lay out its tree: everything that can refuse it, with no
/// model turn.
fn prepare(shared: &Shared, loaded: &Loaded) -> Prepared {
    let started = Instant::now();
    let case = &loaded.case;
    let mut report = CaseReport {
        name: case.name.clone(),
        file: ShownPath::of(&shared.ctx.cwd, &loaded.file),
        commit: case.commit.clone(),
        ending: match shared.mode {
            Mode::Check => Ending::Ready,
            Mode::Run => Ending::Passed,
        },
        warnings: Vec::new(),
        notices: Vec::new(),
        placements: Vec::new(),
        expectations: case
            .expect
            .iter()
            .map(|e| ExpectationReport {
                rule: e.rule.clone(),
                expected: e.ask.clone(),
                outcome: Outcome::Unchecked,
                actual: None,
                reason: None,
                place: None,
                cited: Vec::new(),
            })
            .collect(),
        timings: Timings::default(),
        commits_walked: 0,
        files_placed: 0,
    };

    let validated =
        validate::check_case(&shared.repo, &shared.pull_requests, case).map(|checked| {
            checked.and_then(|commit| expectation_refusal(shared, case).map_or(Ok(commit), Err))
        });
    let validated = validated
        .and_then(|checked| checked.map_err(Error::Refused))
        .and_then(|commit| {
            let spots = find_places(&shared.repo, case, &commit, &mut report)?;
            Ok((commit, spots))
        });
    report.timings.validate = started.elapsed().as_secs_f64();
    let laid_out =
        validated.and_then(|(commit, spots)| lay_out(shared, case, commit, spots, &mut report));
    let work = match laid_out {
        Ok(work) => Some(work),
        Err(error) => {
            report.ending = ending(error);
            None
        }
    };
    report.timings.total = started.elapsed().as_secs_f64();
    Prepared { report, work }
}

/// Where each carried file goes in the case's judged tree.
fn lay_out(
    shared: &Shared,
    case: &Case,
    commit: Commit,
    spots: BTreeMap<usize, Spot>,
    report: &mut CaseReport,
) -> Result<Work> {
    let rules = case_instructions(&shared.ctx.settings, case)?;
    let plan = place::plan(&shared.repo, &commit, &shared.carry, &rules).map_err(|e| match e {
        Error::Refused(refusal) => Error::Refused(Refusal {
            message: format!("{}: {}", Asker::Case(&case.name), refusal.message),
            ..refusal
        }),
        other => other,
    })?;
    report.timings.follow = plan.follow_secs;
    report.commits_walked = plan.commits_walked;
    report.files_placed = plan.placements.len();
    report.placements = plan.placements.clone();
    report.notices = plan.notices.clone();
    Ok(Work {
        commit,
        spots,
        rules,
        plan,
    })
}

/// Run a prepared case, unless preparing it already ended it. Only an llmlint
/// too old for any case is an error.
fn execute(shared: &Shared, case: &Case, prepared: &Prepared) -> Result<CaseReport> {
    let started = Instant::now();
    let mut report = prepared.report.clone();
    let Some(work) = &prepared.work else {
        return Ok(report);
    };
    match run_case(shared, case, work, &mut report) {
        Ok(()) => {}
        Err(error @ Error::LlmlintTooOld { .. }) => return Err(error),
        Err(error) => report.ending = ending(error),
    }
    report.timings.total += started.elapsed().as_secs_f64();
    Ok(report)
}

/// How a case an error stopped ends: refused when that is what the error says.
fn ending(error: Error) -> Ending {
    match error {
        Error::Refused(refusal) => Ending::Refused { refusal },
        error => Ending::Errored {
            error: error.to_string(),
        },
    }
}

fn acknowledged(shared: &Shared, case: &Case) -> BTreeSet<WarningKey> {
    shared
        .ctx
        .settings
        .acknowledge
        .iter()
        .chain(&case.acknowledge)
        .cloned()
        .collect()
}

/// Run a laid-out case in a snapshot of its own, closed however the steps in it
/// end.
fn run_case(shared: &Shared, case: &Case, work: &Work, report: &mut CaseReport) -> Result<()> {
    let Work { commit, plan, .. } = work;
    let accepted = acknowledged(shared, case);
    let mut warnings: Vec<(WarningKey, String)> = plan
        .warnings
        .iter()
        .map(|w| (w.key.clone(), w.message.clone()))
        .collect();

    let opened = Instant::now();
    let root = &shared.repo.root;
    let mut snapshot =
        Snapshot::open(root, commit.parents.first()).map_err(|e| Error::repository(root, e))?;
    report.timings.open = opened.elapsed().as_secs_f64();
    let outcome = in_snapshot(shared, case, work, &mut snapshot, report);
    let closing = Instant::now();
    let path = snapshot.path().to_path_buf();
    let closed = snapshot.close().map_err(|e| Error::repository(&path, e));
    report.timings.close = closing.elapsed().as_secs_f64();
    let lint_warnings = outcome?;
    closed?;
    warnings.extend(lint_warnings);
    report.warnings = warnings
        .into_iter()
        .map(|(key, message)| Warning {
            acknowledged: accepted.contains(&key),
            key,
            message,
        })
        .collect();
    Ok(())
}

/// Place, apply, and for `run`, lint and decide. Returns the lint's warnings
/// as (key, message).
fn in_snapshot(
    shared: &Shared,
    case: &Case,
    work: &Work,
    snapshot: &mut Snapshot,
    report: &mut CaseReport,
) -> Result<Vec<(WarningKey, String)>> {
    let applied = place::apply(snapshot, &work.commit, &work.plan, &work.rules)?;
    report.timings.place = applied.place_secs;
    report.timings.apply = applied.apply_secs;
    if shared.mode == Mode::Check {
        return Ok(Vec::new());
    }
    let linted = Instant::now();
    let settings = &shared.ctx.settings;
    let mut args = settings.lint_args();
    args.extend(settings.rule_args(case.expect.iter().map(|e| &*e.rule)));
    let kept = shared.recorder.as_ref().map(Recorder::begin_lint);
    let lint = shared.llmlint.lint(snapshot.path(), &args, kept)?;
    report.timings.lint = linted.elapsed().as_secs_f64();
    let lint = match lint {
        Ok(lint) => lint,
        Err(error) => {
            report.ending = Ending::Errored { error };
            return Ok(Vec::new());
        }
    };
    let warnings = lint
        .warnings
        .iter()
        .map(|warning| match warning {
            ReportWarning::UnknownRuleIgnore { path, line, rule } => (
                WarningKey::UnknownRuleIgnore {
                    path: path.clone(),
                    rule: rule.clone(),
                },
                format!(
                    "{path}:{line} ignores rule {rule:?}, which no config llmlint loads at this \
                     commit declares; the ignore suppresses nothing"
                ),
            ),
        })
        .collect();
    let decided = if lint.errors.is_empty() {
        let judged = Instant::now();
        let decided = decide(shared, case, &work.spots, &lint, snapshot.path(), report);
        report.timings.judge = judged.elapsed().as_secs_f64();
        decided
    } else {
        report.ending = Ending::Errored {
            error: format!("llmlint's judge failed: {}", lint.errors.join("; ")),
        };
        Ok(())
    };
    if let Some(recorder) = &shared.recorder {
        recorder.note(snapshot.path(), report, &lint);
    }
    decided.map(|()| warnings)
}

/// Decide every expectation from the lint report, those only a rationale can
/// decide in one judge call.
fn decide(
    shared: &Shared,
    case: &Case,
    spots: &BTreeMap<usize, Spot>,
    lint: &LintReport,
    tree: &Path,
    report: &mut CaseReport,
) -> Result<()> {
    let by_rule: BTreeMap<&str, &RuleResult> = lint.rules.iter().map(|r| (&*r.name, r)).collect();
    let mut items: Vec<(usize, judge::Item)> = Vec::new();
    for (index, expectation) in case.expect.iter().enumerate() {
        let entry = &mut report.expectations[index];
        let result = by_rule.get(&*expectation.rule);
        let outcome = result.map_or(LintOutcome::NotRelevant, |r| r.outcome);
        entry.actual = Some(outcome);
        let judged = result.is_some_and(|r| r.judged());
        let outcome = outcome.as_str();
        match expectation.ask.clone() {
            Ask::Result(verdict) => {
                if !judged {
                    entry.outcome = Outcome::Unmet;
                    entry.reason = Some(format!(
                        "rule {:?} was not relevant to the commit's change (llmlint: {outcome}), \
                         so it did not {}",
                        expectation.rule,
                        verdict.as_str()
                    ));
                } else if result.is_some_and(|r| r.outcome == verdict.outcome()) {
                    entry.outcome = Outcome::Met;
                } else {
                    entry.outcome = Outcome::Unmet;
                    entry.reason = Some(format!(
                        "expected rule {:?} to {}, but it {}ed{}",
                        expectation.rule,
                        verdict.as_str(),
                        outcome,
                        result
                            .and_then(|r| r.rationale.clone())
                            .map_or(String::new(), |why| format!(": {why}"))
                    ));
                }
            }
            Ask::Relevant(relevant) => {
                if judged == relevant {
                    entry.outcome = Outcome::Met;
                } else {
                    entry.outcome = Outcome::Unmet;
                    entry.reason = Some(if relevant {
                        format!(
                            "expected rule {:?} to be relevant to the commit's change, but \
                             llmlint did not judge it ({outcome})",
                            expectation.rule
                        )
                    } else {
                        format!(
                            "expected rule {:?} not to be relevant to the commit's change, but \
                             llmlint judged it ({outcome})",
                            expectation.rule
                        )
                    });
                }
            }
            Ask::At(at) if result.is_some_and(|r| r.outcome == LintOutcome::Fail) => {
                entry.cited = result.map(|r| r.cited()).unwrap_or_default();
                let met = spots.get(&index).is_some_and(|spot| {
                    entry
                        .cited
                        .iter()
                        .any(|cited| spot.holds(cited.file.as_str(), cited.range))
                });
                if met {
                    entry.outcome = Outcome::Met;
                } else {
                    entry.outcome = Outcome::Unmet;
                    let named: Vec<String> = entry.cited.iter().map(Cited::to_string).collect();
                    entry.reason = Some(format!(
                        "expected rule {:?} to fail at {at}, but llmlint named {}",
                        expectation.rule,
                        if named.is_empty() {
                            "no line".to_string()
                        } else {
                            format!("only {}", named.join(", "))
                        }
                    ));
                }
            }
            Ask::Rationale(_) | Ask::At(_) => {
                let rationale = result.filter(|_| judged).and_then(|r| r.rationale.clone());
                let question = match &expectation.ask {
                    Ask::Rationale(text) => Some(judge::Question::Says(text.clone())),
                    _ => spots
                        .get(&index)
                        .map(|spot| judge::Question::About(spot.place.clone())),
                };
                match rationale.zip(question) {
                    Some((rationale, question)) => items.push((
                        index,
                        judge::Item {
                            id: ExpectationId::at(index),
                            rule: expectation.rule.clone(),
                            rationale,
                            question,
                        },
                    )),
                    None => {
                        entry.outcome = Outcome::Unmet;
                        entry.reason = Some(if judged {
                            format!("llmlint gave no rationale for rule {:?}", expectation.rule)
                        } else {
                            format!(
                                "rule {:?} was not relevant to the commit's change (llmlint: \
                             {outcome}), so it has no rationale",
                                expectation.rule
                            )
                        });
                    }
                }
            }
        }
    }
    if !items.is_empty() {
        let asked: Vec<judge::Item> = items.iter().map(|(_, item)| item.clone()).collect();
        let bin = shared
            .oneharness
            .as_ref()
            .expect("a case that may need the judge located oneharness");
        match judge::decide(&shared.ctx.settings.judge, &bin.program, tree, &asked)? {
            Ok(answers) => {
                for (index, item) in &items {
                    let answer = &answers[&item.id];
                    let entry = &mut report.expectations[*index];
                    entry.outcome = if answer.met {
                        Outcome::Met
                    } else {
                        Outcome::Unmet
                    };
                    entry.reason = Some(answer.reason.to_string());
                }
            }
            Err(error) => {
                report.ending = Ending::Errored { error };
                return Ok(());
            }
        }
    }
    if report
        .expectations
        .iter()
        .any(|e| e.outcome == Outcome::Unmet)
    {
        report.ending = Ending::Failed;
    }
    Ok(())
}

/// What `register` added.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct Registered {
    /// The case file it was added to, relative to the working directory when
    /// inside it.
    pub file: ShownPath,
    /// Whether the settings' `cases` globs select that file.
    pub selected: bool,
    /// The case, with no expectations yet.
    pub case: Case,
}

/// A case name from a subject: lower-case words joined by `-`.
fn slug(subject: &str) -> String {
    let mut out = String::new();
    for c in subject.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 60 {
            break;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Register `rev`, in `pull_request`'s history or else HEAD's: refuse it as a
/// case on it would be refused, else add a case for it to `file` (else the
/// default case file).
pub fn register(
    ctx: &Context,
    rev: &str,
    pull_request: Option<PullRequest>,
    name: Option<&CaseName>,
    file: Option<&Path>,
) -> Result<Registered> {
    let repo = Repo::open(&ctx.cwd)?;
    let asker = Asker::Register(rev);
    let within = PullRequests::gather(&repo, pull_request.map(|number| (number, rev)))?
        .within(&repo, pull_request, rev, asker)?
        .map_err(Error::Refused)?;
    let Some(found) = repo.commit(rev)? else {
        let nor = within.nor_clause();
        return Err(Error::Refused(match repo.shallow_remedy()? {
            Some(remedy) => Refusal::new(
                RefusalKind::HistoryMissing,
                format!(
                    "{asker} is not in this shallow clone{nor}, so the history it needs may be \
                     missing. {remedy} Then register again"
                ),
            ),
            None => Refusal::new(
                RefusalKind::NotACommit,
                format!("{asker} names no commit in this repository{nor}"),
            ),
        }));
    };
    let id = |sha: &onevcs::Sha| {
        CommitId::try_from(sha.0.as_str()).map_err(|reason| Error::Repository {
            repo: repo.root.clone(),
            reason,
        })
    };
    let commit = validate::check_commit(&repo, &id(&found.id)?, &within, None, asker)?
        .map_err(Error::Refused)?;
    let commit_id = id(&commit.id)?;
    let existing = cases::discover(&ctx.cases_root, &ctx.settings.cases)?;
    let taken: BTreeSet<&str> = existing.iter().map(|l| &*l.case.name).collect();
    let name = match name {
        Some(name) => {
            let name = name.clone();
            if taken.contains(&*name) {
                return Err(Error::Usage(format!(
                    "a case named {:?} already exists; pass another --name",
                    &*name
                )));
            }
            name
        }
        None => {
            let base = Some(slug(&commit.summary))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "case".to_string());
            let name = if taken.contains(base.as_str()) {
                format!("{base}-{}", &commit_id[..12])
            } else {
                base
            };
            CaseName::try_from(name).map_err(Error::Usage)?
        }
    };
    let case = Case {
        name,
        commit: commit_id,
        pull_request,
        base: commit.parents.first().map(id).transpose()?,
        // A commit with a blank subject stores none.
        subject: NonBlank::try_from(commit.summary.clone()).ok(),
        instructions: Default::default(),
        acknowledge: Vec::new(),
        expect: Vec::new(),
    };
    let path = match file {
        Some(file) => ctx.cwd.join(file),
        None => ctx.cases_root.join(DEFAULT_CASE_FILE),
    };
    cases::add_case(&path, &case)?;
    let selected = path.strip_prefix(&ctx.cases_root).is_ok_and(|relative| {
        ctx.settings
            .cases
            .iter()
            .any(|glob| glob.compiled().compile_matcher().is_match(relative))
    });
    Ok(Registered {
        file: ShownPath::of(&ctx.cwd, &path),
        selected,
        case,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_subject_slugs_to_a_case_name() {
        assert_eq!(
            slug("feat(api): Add the /v2 route!"),
            "feat-api-add-the-v2-route"
        );
        assert_eq!(slug("..."), "");
        assert!(slug(&"word ".repeat(40)).len() <= 60);
    }
}
