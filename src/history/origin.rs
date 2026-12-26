//! The one seam every question reads history through. It knows runs, and nothing
//! of where they are kept: files, sessions and paths belong to what implements it.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::documents::{
    CommandName, CommitId, Conversation, Counts, DiffFacts, DiffFile, Directory, DiscoveredBy,
    Discovery, HistoryDiff, HistoryPrune, HistoryRun, HistoryUsage, Outcome, PatchRetention,
    PruneMode, Recorded, RepositoryId, RunId, RunRow, Timestamp, ToolVersion, Unavailable,
};
use super::query::{PruneRuns, Window};
use crate::errors::{Error, Result};

/// The rules a set of runs were judged by: each rule's id, with the digest of its
/// wording where that was recorded. Runs under one rule set share one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Declared {
    pub rules: Vec<(String, Option<String>)>,
}

/// The change a run judged, as it was recorded: held to its form only where a
/// document gives it, since most runs a question reads are never shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Change {
    pub base: Option<String>,
    pub head: Option<String>,
    /// Each file, with its lines added and removed.
    pub files: Vec<(String, Option<u64>, Option<u64>)>,
    pub patch: PatchRetention,
}

impl Change {
    pub fn of(facts: &DiffFacts) -> Self {
        let id = |at: &Option<CommitId>| at.as_ref().map(|at| at.as_str().to_string());
        Change {
            base: id(&facts.base),
            head: id(&facts.head),
            files: facts
                .files
                .iter()
                .map(|f| (f.path.as_str().to_string(), f.added, f.removed))
                .collect(),
            patch: facts.patch,
        }
    }

    pub fn facts(&self) -> Result<DiffFacts> {
        Ok(DiffFacts {
            base: read_some(&self.base)?,
            head: read_some(&self.head)?,
            base_url: None,
            head_url: None,
            compare_url: None,
            files: self
                .files
                .iter()
                .map(|(path, added, removed)| {
                    Ok(DiffFile {
                        path: read(path)?,
                        added: *added,
                        removed: *removed,
                    })
                })
                .collect::<Result<Vec<_>>>()?,
            patch: self.patch,
        })
    }
}

/// One run, briefly: what a question over many runs needs of each.
#[derive(Debug, Clone)]
pub(crate) struct Summary {
    pub id: String,
    pub timestamp: String,
    pub command: String,
    pub llmlint_version: Option<String>,
    pub exit_code: Option<i32>,
    pub repository: Option<String>,
    pub directory: Option<String>,
    pub diff: Option<Change>,
    pub labels: BTreeMap<String, String>,
    pub harness_labels: BTreeMap<String, String>,
    pub recorded: Recorded,
    pub discovered_by: DiscoveredBy,
    pub declared: Arc<Declared>,
    /// How each declared rule came out, in order; `None` where the run did not
    /// select it.
    pub outcomes: Vec<Option<Outcome>>,
    /// The sessions that judged in it, and the records they hold.
    pub sessions: Vec<String>,
}

impl Summary {
    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for outcome in self.outcomes.iter().flatten() {
            count(&mut counts, *outcome);
        }
        counts
    }

    /// The run as documents give it.
    pub fn row(&self) -> Result<RunRow> {
        Ok(RunRow {
            id: read::<RunId>(&self.id)?,
            timestamp: read::<Timestamp>(&self.timestamp)?,
            command: read::<CommandName>(&self.command)?,
            llmlint_version: read_some::<ToolVersion>(&self.llmlint_version)?,
            exit_code: self.exit_code,
            repository: read_some::<RepositoryId>(&self.repository)?,
            directory: read_some::<Directory>(&self.directory)?,
            counts: self.counts(),
            diff: self.diff.as_ref().map(Change::facts).transpose()?,
            labels: read_labels(&self.labels)?,
            harness_labels: read_labels(&self.harness_labels)?,
            recorded: self.recorded,
            discovered_by: self.discovered_by.clone(),
        })
    }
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

/// Hold recorded text to the form a document gives it.
pub(crate) fn read<T: TryFrom<String, Error = String>>(text: &str) -> Result<T> {
    T::try_from(text.to_string()).map_err(|e| Error::History(format!("a recorded run holds {e}")))
}

fn read_some<T: TryFrom<String, Error = String>>(text: &Option<String>) -> Result<Option<T>> {
    text.as_deref().map(read).transpose()
}

fn read_labels<K, V>(labels: &BTreeMap<String, String>) -> Result<BTreeMap<K, V>>
where
    K: TryFrom<String, Error = String> + Ord,
    V: TryFrom<String, Error = String>,
{
    labels
        .iter()
        .map(|(k, v)| Ok((read(k)?, read(v)?)))
        .collect()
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
    fn run(&self, id: &str) -> Result<Option<HistoryRun>>;

    /// The change one run judged, without addresses.
    fn diff(&self, id: &str) -> Result<Option<HistoryDiff>>;

    /// One conversation of a run, with its records as its harness gives them.
    fn conversation(&self, id: &str, index: u32) -> Result<Option<Transcript<Vec<Value>>>>;

    /// The same conversation as its harness writes it for a person.
    fn conversation_text(&self, id: &str, index: u32) -> Result<Option<Transcript<String>>>;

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
    Repository(String),
    Directory(String),
    Unknown,
}

impl Summary {
    pub fn home(&self) -> Home {
        match (&self.repository, &self.directory) {
            (Some(repository), _) => Home::Repository(repository.clone()),
            (None, Some(directory)) => Home::Directory(directory.clone()),
            (None, None) => Home::Unknown,
        }
    }

    pub fn within(&self, window: &Window) -> bool {
        window.covers(&self.timestamp)
    }
}
