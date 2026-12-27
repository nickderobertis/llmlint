//! The one seam every question reads history through. It knows runs, and nothing
//! of where they are kept: files, sessions and paths belong to what implements it.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use super::documents::{
    Conversation, Counts, Digest, Directory, DiscoveredBy, Discovery, HistoryDiff, HistoryPrune,
    HistoryRecordId, HistoryRun, HistoryUsage, Outcome, PruneMode, RepositoryId, RuleId, RuleSet,
    RunId, RunRow, SessionId, Unavailable,
};
use super::query::PruneRuns;
use crate::errors::{Error, Result};

/// The rules a set of runs were judged by: each rule's id, with the digest of its
/// wording where that was recorded. Runs under one rule set share one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Declared {
    pub rules: Vec<(RuleId, Option<Digest>)>,
}

/// One run, briefly: what a question over many runs needs of each.
#[derive(Debug, Clone)]
pub(crate) struct Summary {
    /// The run as documents give it, without addresses.
    pub row: RunRow,
    pub declared: Arc<Declared>,
    /// How each declared rule came out, in order; `None` where the run did not
    /// select it.
    pub outcomes: Vec<Option<Outcome>>,
    /// The sessions that judged in it.
    pub sessions: Vec<SessionId>,
    /// The records those sessions hold of it.
    pub records: Vec<HistoryRecordId>,
}

impl Summary {
    /// What `run` is, briefly.
    pub fn of(run: &HistoryRun) -> Summary {
        let came_out: HashMap<&RuleId, Outcome> = run
            .outcomes
            .iter()
            .map(|o| (&o.rule_id, o.outcome))
            .collect();
        let rules: Vec<(RuleId, Option<Digest>)> = match &run.rule_set {
            Some(set) => set
                .rules
                .iter()
                .map(|r| (r.id.clone(), Some(r.digest.clone())))
                .collect(),
            None => run
                .outcomes
                .iter()
                .map(|o| (o.rule_id.clone(), None))
                .collect(),
        };
        let conversations = &run.conversations;
        Summary {
            row: run.row.clone(),
            outcomes: rules
                .iter()
                .map(|(id, _)| came_out.get(id).copied())
                .collect(),
            declared: Arc::new(Declared { rules }),
            sessions: conversations
                .iter()
                .filter_map(|c| c.session.clone())
                .collect(),
            records: conversations
                .iter()
                .flat_map(|c| c.history_ids.clone())
                .collect(),
        }
    }
}

/// A rule set known without any run of it.
#[derive(Debug, Clone)]
pub(crate) struct Declaration {
    pub discovered_by: DiscoveredBy,
    pub set: RuleSet,
}

pub(crate) fn count(counts: &mut Counts, outcome: Outcome) {
    *match outcome {
        Outcome::Pass => &mut counts.pass,
        Outcome::Fail => &mut counts.fail,
        Outcome::NotRelevant => &mut counts.not_relevant,
        Outcome::Skipped => &mut counts.skipped,
        Outcome::Ignored => &mut counts.ignored,
        Outcome::Errored => &mut counts.errored,
    } += 1;
}

/// A conversation of a run, and its records or why there are none.
pub(crate) type Transcript<T> = (Conversation, std::result::Result<T, Unavailable>);

/// Conversation `index` of `run`.
pub(crate) fn nth_conversation(run: &HistoryRun, index: u32) -> Result<Conversation> {
    let id = run.row.id.as_str();
    let conversation = run.conversations.get(index as usize).cloned();
    conversation.ok_or_else(|| {
        Error::NotRecorded(match run.conversations.len() {
            0 => format!("run {id} has no conversations"),
            count => format!(
                "run {id} has no conversation {index}; they are numbered 0 to {}",
                count - 1
            ),
        })
    })
}

/// A history to ask.
pub(crate) trait Origin {
    /// Where each part of it stands.
    fn discovery(&self) -> Vec<Discovery>;

    /// Every run, newest first.
    fn summaries(&self) -> Result<Vec<Summary>>;

    /// Every rule set known apart from the runs judged by it, without addresses.
    fn declarations(&self) -> Result<Vec<Declaration>>;

    /// One run whole, without addresses.
    fn run(&self, id: &RunId) -> Result<Option<HistoryRun>>;

    /// The change one run judged, without addresses.
    fn diff(&self, id: &RunId) -> Result<Option<HistoryDiff>>;

    /// One conversation of a run, with its records as its harness gives them.
    fn conversation(&self, id: &RunId, index: u32) -> Result<Option<Transcript<Vec<Value>>>>;

    /// The same conversation as its harness writes it for a person.
    fn conversation_text(&self, id: &RunId, index: u32) -> Result<Option<Transcript<String>>>;

    fn usage(&self) -> Result<HistoryUsage>;

    fn prune(
        &self,
        runs: &PruneRuns,
        repository: Option<&RepositoryId>,
        mode: PruneMode,
    ) -> Result<HistoryPrune>;
}

/// What a run is kept with, where a limit counts a repository's runs: its
/// repository, else the directory it ran in on its machine.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Home {
    Repository(RepositoryId),
    Directory(DiscoveredBy, Directory),
    Unknown(DiscoveredBy),
}

impl Home {
    pub fn of(row: &RunRow) -> Self {
        match (&row.repository, &row.directory) {
            (Some(repository), _) => Home::Repository(repository.clone()),
            (None, Some(directory)) => {
                Home::Directory(row.discovered_by.clone(), directory.clone())
            }
            (None, None) => Home::Unknown(row.discovered_by.clone()),
        }
    }
}
