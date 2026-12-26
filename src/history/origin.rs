//! The one seam every question reads history through. It knows runs, and nothing
//! of where they are kept: files, sessions and paths belong to what implements it.

use std::sync::Arc;

use serde_json::Value;

use super::documents::{
    Conversation, Counts, Digest, Directory, Discovery, HistoryDiff, HistoryPrune, HistoryRecordId,
    HistoryRun, HistoryUsage, Outcome, PruneMode, RepositoryId, RuleId, RunId, RunRow, SessionId,
    Unavailable,
};
use super::query::PruneRuns;
use crate::errors::Result;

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

/// Add one `outcome`.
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

/// A history to ask.
pub(crate) trait Origin {
    /// Where each part of it stands.
    fn discovery(&self) -> Vec<Discovery>;

    /// Every run, newest first.
    fn summaries(&self) -> Result<Vec<Summary>>;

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
/// repository, else the directory it ran in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Home {
    Repository(RepositoryId),
    Directory(Directory),
    Unknown,
}

impl Home {
    pub fn of(row: &RunRow) -> Self {
        match (&row.repository, &row.directory) {
            (Some(repository), _) => Home::Repository(repository.clone()),
            (None, Some(directory)) => Home::Directory(directory.clone()),
            (None, None) => Home::Unknown,
        }
    }
}
