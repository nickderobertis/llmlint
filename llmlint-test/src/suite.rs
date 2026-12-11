//! The commands over a suite: `check` and `run` (every selected case through
//! validate, snapshot, place, apply, and for `run` llmlint and the judge), and
//! `register`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use onevcs::history::{Commit, Snapshot};

use crate::carry::{self, CarrySet};
use crate::cases::{self, Ask, Case, Loaded};
use crate::error::{Error, Result};
use crate::judge;
use crate::llmlint::{LintReport, Llmlint, RuleResult, Today};
use crate::place::{self, Plan, Rules};
use crate::repo::{slash, Repo};
use crate::report::{
    CaseReport, ExpectationReport, Mode, Outcome, Status, SuiteReport, Timings, Warning,
};
use crate::settings::{self, Settings, DEFAULT_FILE};
use crate::validate::{self, Refusal};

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
        let cwd = std::path::absolute(cwd).map_err(|e| Error::io("resolve", cwd, e))?;
        if !cwd.is_dir() {
            return Err(Error::Usage(format!(
                "the working directory {} is not a directory",
                cwd.display()
            )));
        }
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
        let settings = settings::resolve(file.as_deref(), env, set)?;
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

/// `path` relative to `base` when inside it, `/`-separated.
fn shown(base: &Path, path: &Path) -> String {
    path.strip_prefix(base)
        .map_or_else(|_| path.display().to_string(), slash)
}

/// The cases `filters` select (each a case name or a glob over names); every
/// filter must select one.
fn select(loaded: Vec<Loaded>, filters: &[String]) -> Result<Vec<Loaded>> {
    if filters.is_empty() {
        return Ok(loaded);
    }
    let mut matchers = Vec::new();
    for filter in filters {
        let glob = globset::Glob::new(filter)
            .map_err(|e| Error::Usage(format!("case filter {filter:?}: {e}")))?;
        matchers.push((filter, glob.compile_matcher()));
    }
    for (filter, matcher) in &matchers {
        if !loaded.iter().any(|l| matcher.is_match(&l.case.name)) {
            let names: Vec<&str> = loaded.iter().map(|l| l.case.name.as_str()).collect();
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
        .filter(|l| matchers.iter().any(|(_, m)| m.is_match(&l.case.name)))
        .collect())
}

/// What every case of one command shares.
struct Shared<'a> {
    ctx: &'a Context,
    repo: Repo,
    llmlint: Llmlint,
    today: Today,
    carry: CarrySet,
    mode: Mode,
}

/// Run `check` or `run` over the cases `filters` select.
pub fn run_suite(
    ctx: &Context,
    mode: Mode,
    filters: &[String],
    deny_warnings: bool,
) -> Result<SuiteReport> {
    let started = Instant::now();
    let repo = Repo::open(&ctx.cwd)?;
    let loaded = select(
        cases::discover(&ctx.cases_root, &ctx.settings.cases)?,
        filters,
    )?;
    let llmlint = Llmlint::probe(&ctx.settings.llmlint.bin, &repo.root)?;
    let today = llmlint.today(&repo.root)?;
    let carry = carry::resolve(&repo.root, &ctx.settings.instructions.names, &today)?;
    prefetch_history(&repo, &loaded, ctx.settings.max_parallel);
    let shared = Shared {
        ctx,
        repo,
        llmlint,
        today,
        carry,
        mode,
    };
    let setup_seconds = started.elapsed().as_secs_f64();

    let slots: Vec<Mutex<Option<Result<CaseReport>>>> =
        loaded.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    let workers = ctx.settings.max_parallel.min(loaded.len()).max(1);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::SeqCst);
                let Some(case) = loaded.get(index) else { break };
                let result = run_case(&shared, case);
                *slots[index].lock().expect("lock") = Some(result);
            });
        }
    });
    let mut reports = Vec::new();
    for slot in slots {
        let result = slot.into_inner().expect("lock").expect("every case ran");
        reports.push(result?);
    }
    Ok(SuiteReport::new(
        mode,
        shared.llmlint.version.clone(),
        reports,
        deny_warnings,
        setup_seconds,
        started.elapsed().as_secs_f64(),
    ))
}

/// Read, in parallel, the changes of every first-parent commit any case
/// follows moves through (HEAD back to its commit), so the cases share them.
/// A case whose commit does not hold is skipped: its validation reports it.
fn prefetch_history(repo: &Repo, loaded: &[Loaded], workers: usize) {
    let mut seen = BTreeSet::new();
    let mut walk: Vec<Commit> = Vec::new();
    for case in loaded {
        let Ok(Some(commit)) = repo.commit(&case.case.commit) else {
            continue;
        };
        if !repo.is_ancestor(&commit.id, &repo.head.id).unwrap_or(false) {
            continue;
        }
        for step in repo.first_parents_since(&commit.id).unwrap_or_default() {
            if seen.insert(step.id.0.clone()) {
                walk.push(step);
            }
        }
    }
    repo.prefetch_changes(&walk, workers);
}

/// The instruction settings for one case: the settings', with the case's
/// map entries over them and its ignore globs beside them.
fn case_rules(settings: &Settings, case: &Case) -> Result<Rules> {
    let mut map = settings.instructions.map.clone();
    map.extend(case.instructions.map.clone());
    let globs: Vec<&String> = settings
        .instructions
        .ignore
        .iter()
        .chain(&case.instructions.ignore)
        .collect();
    let ignore = if globs.is_empty() {
        None
    } else {
        let mut builder = globset::GlobSetBuilder::new();
        for glob in globs {
            builder.add(globset::Glob::new(glob).map_err(|e| Error::Setting {
                setting: "instructions.ignore".to_string(),
                reason: format!("{glob:?}: {e}"),
            })?);
        }
        Some(builder.build().map_err(|e| Error::Setting {
            setting: "instructions.ignore".to_string(),
            reason: e.to_string(),
        })?)
    };
    Ok(Rules {
        names: settings.instructions.names.clone(),
        map,
        ignore,
    })
}

fn expected_text(ask: &Ask) -> String {
    match ask {
        Ask::Result(verdict) => format!("result: {}", verdict.as_str()),
        Ask::Relevant(relevant) => format!("relevant: {relevant}"),
        Ask::Rationale(text) => format!("rationale: {text}"),
    }
}

/// The refusals decided from today's configs before any model turn: an
/// expectation naming an undeclared rule, or asking a rationale of a rule
/// whose rationales are off.
fn expectation_refusal(shared: &Shared, case: &Case) -> Option<Refusal> {
    let run_setting = shared
        .ctx
        .settings
        .args_rationales()
        .or(shared.today.rationales)
        .unwrap_or(true);
    for expectation in &case.expect {
        let Some(own) = shared.today.rules.get(&expectation.rule) else {
            return Some(validate::unknown_rule(&case.name, &expectation.rule));
        };
        if expectation.rationale.is_some() && !own.unwrap_or(run_setting) {
            return Some(validate::rationales_off(
                &case.name,
                &expectation.rule,
                *own == Some(false),
            ));
        }
    }
    None
}

fn run_case(shared: &Shared, loaded: &Loaded) -> Result<CaseReport> {
    let started = Instant::now();
    let case = &loaded.case;
    let mut report = CaseReport {
        name: case.name.clone(),
        file: shown(&shared.ctx.cwd, &loaded.file),
        commit: case.commit.clone(),
        status: match shared.mode {
            Mode::Check => Status::Ready,
            Mode::Run => Status::Passed,
        },
        refusal: None,
        error: None,
        warnings: Vec::new(),
        notices: Vec::new(),
        placements: Vec::new(),
        expectations: case
            .expect
            .iter()
            .map(|e| ExpectationReport {
                rule: e.rule.clone(),
                expected: e.ask().map(|a| expected_text(&a)).unwrap_or_default(),
                outcome: Outcome::Unchecked,
                actual: None,
                reason: None,
            })
            .collect(),
        timings: Timings::default(),
        commits_walked: 0,
        files_placed: 0,
    };

    let validated = validate::check_case(
        &shared.repo,
        &case.name,
        &case.commit,
        case.base.as_deref(),
        case.subject.as_deref(),
    )
    .map(|checked| {
        checked.and_then(|commit| expectation_refusal(shared, case).map_or(Ok(commit), Err))
    });
    report.timings.validate = started.elapsed().as_secs_f64();
    let commit = match validated {
        Ok(Ok(commit)) => commit,
        Ok(Err(refusal)) => {
            report.status = Status::Refused;
            report.refusal = Some(refusal);
            report.timings.total = started.elapsed().as_secs_f64();
            return Ok(report);
        }
        Err(error) => return Ok(errored(report, error, started)),
    };

    match prepare_and_run(shared, case, &commit, &mut report) {
        Ok(()) => {}
        Err(error @ Error::LlmlintTooOld { .. }) => return Err(error),
        Err(error) => report = errored(report, error, started),
    }
    report.timings.total = started.elapsed().as_secs_f64();
    Ok(report)
}

fn errored(mut report: CaseReport, error: Error, started: Instant) -> CaseReport {
    report.status = Status::Errored;
    report.error = Some(error.to_string());
    report.timings.total = started.elapsed().as_secs_f64();
    report
}

fn acknowledged(shared: &Shared, case: &Case) -> BTreeSet<String> {
    shared
        .ctx
        .settings
        .acknowledge
        .iter()
        .chain(&case.acknowledge)
        .cloned()
        .collect()
}

/// Steps 2 to 6 of a validated case. The snapshot is closed however the
/// steps after opening it end.
fn prepare_and_run(
    shared: &Shared,
    case: &Case,
    commit: &Commit,
    report: &mut CaseReport,
) -> Result<()> {
    let rules = case_rules(&shared.ctx.settings, case)?;
    let plan = place::plan(&shared.repo, commit, &shared.carry, &rules)?;
    report.timings.follow = plan.follow_secs;
    report.commits_walked = plan.commits_walked;
    report.files_placed = plan.placements.len();
    report.placements = plan.placements.clone();
    report.notices = plan.notices.clone();
    let accepted = acknowledged(shared, case);
    let mut warnings: Vec<(String, String)> = plan
        .warnings
        .iter()
        .map(|w| (w.key.clone(), w.message.clone()))
        .collect();

    let opened = Instant::now();
    let mut snapshot = Snapshot::open(&shared.repo.root, commit.parents.first()).map_err(|e| {
        Error::Repository {
            repo: shared.repo.root.clone(),
            reason: e.to_string(),
        }
    })?;
    report.timings.open = opened.elapsed().as_secs_f64();
    let outcome = in_snapshot(shared, case, commit, &plan, &rules, &mut snapshot, report);
    let closing = Instant::now();
    let path = snapshot.path().to_path_buf();
    let closed = snapshot.close().map_err(|e| Error::Repository {
        repo: path,
        reason: e.to_string(),
    });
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
    commit: &Commit,
    plan: &Plan,
    rules: &Rules,
    snapshot: &mut Snapshot,
    report: &mut CaseReport,
) -> Result<Vec<(String, String)>> {
    let applied = place::apply(snapshot, commit, plan, rules)?;
    report.timings.place = applied.place_secs;
    report.timings.apply = applied.apply_secs;
    if shared.mode == Mode::Check {
        return Ok(Vec::new());
    }
    let linted = Instant::now();
    let lint = shared
        .llmlint
        .lint(snapshot.path(), &shared.ctx.settings.llmlint.args)?;
    report.timings.lint = linted.elapsed().as_secs_f64();
    let lint = match lint {
        Ok(lint) => lint,
        Err(message) => {
            report.status = Status::Errored;
            report.error = Some(message);
            return Ok(Vec::new());
        }
    };
    let warnings = lint
        .warnings
        .iter()
        .map(|w| {
            (
                format!("unknown-rule-ignore:{}:{}", w.path, w.rule),
                format!(
                    "{}:{} ignores rule {:?}, which no config llmlint loads at this commit \
                     declares; the ignore suppresses nothing",
                    w.path, w.line, w.rule
                ),
            )
        })
        .collect();
    if !lint.errors.is_empty() {
        report.status = Status::Errored;
        report.error = Some(format!(
            "llmlint's judge failed: {}",
            lint.errors.join("; ")
        ));
        return Ok(warnings);
    }
    let judged = Instant::now();
    decide(shared, case, &lint, snapshot.path(), report)?;
    report.timings.judge = judged.elapsed().as_secs_f64();
    Ok(warnings)
}

fn rationale_of(result: &RuleResult) -> Option<String> {
    if let Some(text) = result.rationale.as_ref().filter(|t| !t.trim().is_empty()) {
        return Some(text.clone());
    }
    let opinions: Vec<&str> = result
        .judges
        .iter()
        .filter_map(|j| j.rationale.as_deref())
        .filter(|t| !t.trim().is_empty())
        .collect();
    (!opinions.is_empty()).then(|| opinions.join("\n\n"))
}

/// Decide every expectation from the lint report, the rationale ones in one
/// judge call.
fn decide(
    shared: &Shared,
    case: &Case,
    lint: &LintReport,
    tree: &Path,
    report: &mut CaseReport,
) -> Result<()> {
    let by_rule: BTreeMap<&str, &RuleResult> =
        lint.rules.iter().map(|r| (r.name.as_str(), r)).collect();
    let mut items: Vec<(usize, judge::Item)> = Vec::new();
    for (index, expectation) in case.expect.iter().enumerate() {
        let entry = &mut report.expectations[index];
        let result = by_rule.get(expectation.rule.as_str());
        let outcome = result.map_or("not_relevant", |r| r.outcome.as_str());
        entry.actual = Some(outcome.to_string());
        let judged = result.is_some_and(|r| r.judged());
        let ask = expectation.ask().map_err(|reason| Error::Case {
            path: PathBuf::new(),
            case: case.name.clone(),
            reason,
        })?;
        match ask {
            Ask::Result(verdict) => {
                if !judged {
                    entry.outcome = Outcome::Unmet;
                    entry.reason = Some(format!(
                        "rule {:?} was not relevant to the commit's change (llmlint: {outcome}), \
                         so it did not {}",
                        expectation.rule,
                        verdict.as_str()
                    ));
                } else if outcome == verdict.as_str() {
                    entry.outcome = Outcome::Met;
                } else {
                    entry.outcome = Outcome::Unmet;
                    entry.reason = Some(format!(
                        "expected rule {:?} to {}, but it {}ed{}",
                        expectation.rule,
                        verdict.as_str(),
                        if outcome == "pass" { "pass" } else { "fail" },
                        result
                            .and_then(|r| rationale_of(r))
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
            Ask::Rationale(text) => match result.filter(|_| judged).and_then(|r| rationale_of(r)) {
                Some(rationale) => items.push((
                    index,
                    judge::Item {
                        id: format!("e{}", index + 1),
                        rule: expectation.rule.clone(),
                        rationale,
                        expectation: text,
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
            },
        }
    }
    if !items.is_empty() {
        let asked: Vec<judge::Item> = items.iter().map(|(_, item)| item.clone()).collect();
        match judge::decide(&shared.ctx.settings.judge, tree, &asked)? {
            Ok(answers) => {
                for (index, item) in &items {
                    let answer = &answers[&item.id];
                    let entry = &mut report.expectations[*index];
                    entry.outcome = if answer.met {
                        Outcome::Met
                    } else {
                        Outcome::Unmet
                    };
                    entry.reason = Some(answer.reason.clone());
                }
            }
            Err(message) => {
                report.status = Status::Errored;
                report.error = Some(message);
                return Ok(());
            }
        }
    }
    if report
        .expectations
        .iter()
        .any(|e| e.outcome == Outcome::Unmet)
    {
        report.status = Status::Failed;
    }
    Ok(())
}

/// What `register` added.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
pub struct Registered {
    /// The case file it was added to, relative to the working directory when
    /// inside it.
    pub file: String,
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

/// Register `rev`: refuse it as a case on it would be refused, else add a
/// case for it to `file` (else the default case file).
pub fn register(
    ctx: &Context,
    rev: &str,
    name: Option<&str>,
    file: Option<&Path>,
) -> Result<Registered> {
    let repo = Repo::open(&ctx.cwd)?;
    let label = format!("commit {rev:?}");
    let Some(found) = repo.commit(rev)? else {
        return Err(Error::Refused(if repo.is_shallow()? {
            Refusal {
                kind: "history-missing".to_string(),
                message: format!(
                    "{label} is not in this shallow clone, so the history it needs may be \
                     missing; fetch more history (`git fetch --deepen=<n>`, or `git fetch \
                     --unshallow`) and register again"
                ),
            }
        } else {
            Refusal {
                kind: "not-a-commit".to_string(),
                message: format!("{label} names no commit in this repository"),
            }
        }));
    };
    let commit =
        validate::check_commit(&repo, &found.id.0, None, &label)?.map_err(Error::Refused)?;
    let existing = cases::discover(&ctx.cases_root, &ctx.settings.cases)?;
    let taken: BTreeSet<&str> = existing.iter().map(|l| l.case.name.as_str()).collect();
    let name = match name {
        Some(name) => {
            if taken.contains(name) {
                return Err(Error::Usage(format!(
                    "a case named {name:?} already exists; pass another --name"
                )));
            }
            name.to_string()
        }
        None => {
            let base = Some(slug(&commit.summary))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "case".to_string());
            if taken.contains(base.as_str()) {
                format!("{base}-{}", &commit.id.0[..12])
            } else {
                base
            }
        }
    };
    let case = Case {
        name,
        commit: commit.id.0.clone(),
        base: commit.parents.first().map(|p| p.0.clone()),
        subject: Some(commit.summary.clone()).filter(|s| !s.is_empty()),
        instructions: Default::default(),
        acknowledge: Vec::new(),
        expect: Vec::new(),
    };
    let path = match file {
        Some(file) => ctx.cwd.join(file),
        None => ctx.cases_root.join(DEFAULT_CASE_FILE),
    };
    cases::append(&path, &case)?;
    let selected = path.strip_prefix(&ctx.cases_root).is_ok_and(|relative| {
        ctx.settings.cases.iter().any(|glob| {
            globset::Glob::new(glob).is_ok_and(|g| g.compile_matcher().is_match(relative))
        })
    });
    Ok(Registered {
        file: shown(&ctx.cwd, &path),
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
