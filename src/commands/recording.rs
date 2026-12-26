//! Recording a run: gathering, while `lint` works, what its history needs beside
//! the report, and keeping it when the run ends. Best-effort throughout: a run
//! that cannot be recorded is a warning, and exits as it would have.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::domain::config::Config;
use crate::domain::labels::{self, Labels};
use crate::domain::plan::SkipReason as PlanSkip;
use crate::domain::report::Report;
use crate::domain::verdict::{Outcome as Verdict, RuleOutcome as Tallied, Violation as Found};
use crate::errors::{io_err, Error, Result};
use crate::history::documents::{
    Conversation, ConversationState, FilePath, Judge, JudgeOutcome, Outcome, RuleId, RuleOutcome,
    RuleSet, SkipReason, Violation, Votes,
};
use crate::history::recording::{JudgedDiff, Position, Recording};
use crate::history::History;
use crate::io::configfs::RuleScope;
use crate::io::diff::Endpoints;
use crate::io::files;
use crate::io::history::Settings;
use crate::io::oneharness::JudgeCall;
use crate::io::repository::Checkouts;
use crate::io::rule_set::Declarations;

/// What is known of a run before a judge is asked, which judging takes long enough
/// to outdate: the commit, the diff and the rules in force.
pub(crate) struct Subject {
    directory: PathBuf,
    position: Option<Position>,
    rule_set: RuleSet,
    diff: Option<JudgedDiff>,
}

impl Subject {
    pub fn gather(
        cwd: &Path,
        config: &Config,
        scopes: &BTreeMap<String, Vec<RuleScope>>,
        declarations: &Declarations,
        diff: Option<(Endpoints, Vec<(&PathBuf, &String)>)>,
    ) -> Result<Subject> {
        let directory = std::path::absolute(cwd)
            .map_err(|e| io_err(format!("resolving {}", cwd.display()), e))?;
        let mut checkouts = Checkouts::default();
        let position = checkouts.of(cwd).map(|(checkout, inside)| Position {
            directory: inside.trim_end_matches('/').to_string(),
            commit: checkout.commit,
            held: checkout.held,
        });
        let rule_set = declarations.rule_set(cwd, config, scopes, &mut checkouts)?;
        let diff = diff.map(|(between, files)| JudgedDiff {
            base: between.base,
            head: between.head,
            files: files
                .into_iter()
                .filter_map(|(path, text)| {
                    let path = FilePath::try_from(files::to_slash(path)).ok()?;
                    Some((path, text.clone()))
                })
                .collect(),
        });
        Ok(Subject {
            directory,
            position,
            rule_set,
            diff,
        })
    }
}

/// How the run went, beside its report.
#[derive(Default)]
pub(crate) struct Judged {
    /// The rules selected, by name.
    pub selected: Vec<String>,
    /// Those no judge was asked about, and why.
    pub unasked: HashMap<String, SkipReason>,
    /// What each judge of a rule reported, where it had more than one.
    pub violations: HashMap<String, Vec<Vec<Found>>>,
    /// Each call to a judge, with the rules it was asked about.
    pub calls: Vec<(Vec<String>, JudgeCall)>,
}

/// Why the planner asked no judge.
pub(crate) fn skip_reason(reason: PlanSkip) -> SkipReason {
    match reason {
        PlanSkip::NoFiles => SkipReason::NoFiles,
        PlanSkip::AllFilesIgnored => SkipReason::AllFilesIgnored,
    }
}

/// What a run is called and labelled by.
pub(crate) struct Identity<'a> {
    pub command: &'a str,
    pub config_files: &'a [String],
    pub labels: &'a Labels,
}

/// Keep the run in the history `settings` name. Returns its id.
pub(crate) fn keep(
    settings: &Settings,
    identity: &Identity,
    subject: Subject,
    judged: Judged,
    report: &Report,
) -> Result<String> {
    let directory = settings.dir.as_ref().ok_or_else(|| {
        Error::History(
            "results logging is on but no history directory could be determined (set \
             history.dir or LLMLINT_HISTORY_DIR)"
                .to_string(),
        )
    })?;
    let ids: HashMap<&str, &RuleId> = subject
        .rule_set
        .rules
        .iter()
        .map(|rule| (rule.name.0.as_str(), &rule.id))
        .collect();
    let conversations = judged
        .calls
        .iter()
        .map(|(rules, call)| conversation(rules, call, &ids))
        .collect();
    let outcomes = outcomes(&judged, report, &ids);
    let harness_labels = std::env::var("ONEHARNESS_HISTORY_LABELS")
        .map(|text| labels::from_harness(&text))
        .unwrap_or_default();
    let recording = Recording {
        at: SystemTime::now(),
        command: identity
            .command
            .to_string()
            .try_into()
            .map_err(Error::History)?,
        directory: subject.directory,
        exit_code: report.exit_code(),
        config_files: identity.config_files.to_vec(),
        labels: identity.labels.clone(),
        harness_labels,
        report: report.clone(),
        rule_set: subject.rule_set,
        position: subject.position,
        diff: subject.diff,
        outcomes,
        conversations,
    };
    History::open(directory)?.record(&recording, settings.diffs, settings.max_runs)
}

fn conversation(rules: &[String], call: &JudgeCall, ids: &HashMap<&str, &RuleId>) -> Conversation {
    let session = call.session.as_ref();
    Conversation {
        rules: rules
            .iter()
            .filter_map(|name| ids.get(name.as_str()).map(|id| (*id).clone()))
            .collect(),
        harness: call.harness.clone().and_then(|h| h.try_into().ok()),
        model: call.model.clone().and_then(|m| m.try_into().ok()),
        session: session.map(|s| s.name.clone()),
        project: session.map(|s| s.project.clone()),
        history_dir: session.map(|s| s.history_dir.clone()),
        history_ids: session.map(|s| s.records.clone()).unwrap_or_default(),
        state: match session {
            Some(_) => ConversationState::Recorded,
            None => ConversationState::NotRecorded,
        },
    }
}

/// How each selected rule came out, one the report has no outcome for having
/// errored.
fn outcomes(judged: &Judged, report: &Report, ids: &HashMap<&str, &RuleId>) -> Vec<RuleOutcome> {
    let tallied: HashMap<&str, &Tallied> = report
        .outcomes
        .iter()
        .map(|outcome| (outcome.name.as_str(), outcome))
        .collect();
    let mut asked_in: HashMap<&str, BTreeSet<u32>> = HashMap::new();
    for (index, (rules, _)) in judged.calls.iter().enumerate() {
        for rule in rules {
            asked_in.entry(rule).or_default().insert(index as u32);
        }
    }
    judged
        .selected
        .iter()
        .filter_map(|name| {
            let rule_id = (*ids.get(name.as_str())?).clone();
            let conversations = asked_in
                .get(name.as_str())
                .map(|calls| calls.iter().copied().collect())
                .unwrap_or_default();
            let skip_reason = judged.unasked.get(name).copied();
            let Some(tallied) = tallied.get(name.as_str()) else {
                return Some(RuleOutcome {
                    rule_id,
                    outcome: Outcome::Errored,
                    rationale: None,
                    votes: None,
                    judges: Vec::new(),
                    violations: Vec::new(),
                    skip_reason,
                    conversations,
                });
            };
            let by_judge = judged.violations.get(name);
            Some(RuleOutcome {
                rule_id,
                outcome: match tallied.outcome {
                    Verdict::Pass => Outcome::Pass,
                    Verdict::Fail => Outcome::Fail,
                    Verdict::NotRelevant => Outcome::NotRelevant,
                    Verdict::Skipped => Outcome::Skipped,
                    Verdict::Ignored => Outcome::Ignored,
                },
                rationale: tallied.rationale.clone(),
                votes: skip_reason.is_none().then_some(Votes {
                    total: tallied.votes_total,
                    hold: tallied.votes_hold,
                }),
                judges: tallied
                    .judges
                    .iter()
                    .enumerate()
                    .map(|(i, judge)| Judge {
                        outcome: match (judge.relevant, judge.holds) {
                            (false, _) => JudgeOutcome::NotRelevant,
                            (true, true) => JudgeOutcome::Pass,
                            (true, false) => JudgeOutcome::Fail,
                        },
                        rationale: judge.rationale.clone(),
                        violations: by_judge
                            .and_then(|judges| judges.get(i))
                            .map(|found| violations(found))
                            .unwrap_or_default(),
                    })
                    .collect(),
                violations: violations(&tallied.violations),
                skip_reason,
                conversations,
            })
        })
        .collect()
}

fn violations(found: &[Found]) -> Vec<Violation> {
    found
        .iter()
        .map(|v| Violation {
            file: v.file.clone().and_then(|f| f.try_into().ok()),
            line: v.line,
            end_line: v.end_line,
            message: v.message.clone(),
        })
        .collect()
}
