//! This machine's history as one `Origin`: runs from the [`Store`], and the
//! conversations behind them from wherever their harness recorded them.

use std::path::PathBuf;

use serde_json::Value;

use super::store::{Entry, Store};
use crate::errors::{Error, Result};
use crate::history::documents::{
    Continuation, Conversation, ConversationState, Directory, Discovery, DiscoveryName,
    DiscoveryState, HistoryDiff, HistoryPrune, HistoryRun, HistoryUsage, PruneMode, Recorded,
    RepositoryId, RepositoryUsage, SchemaVersion, Unavailable,
};
use crate::history::origin::{read, Origin, Summary, Transcript};
use crate::history::query::PruneRuns;
use crate::history::transcript::ConversationReader;

/// The name this machine's own history has among its parts.
const NAME: &str = "local";

pub(crate) struct Local {
    pub store: Store,
    pub reader: Box<dyn ConversationReader>,
}

impl Local {
    /// Conversation `index` of run `id`, with what `read` gives for it.
    fn conversation_with<T>(
        &self,
        id: &str,
        index: u32,
        read: impl Fn(&Conversation) -> std::result::Result<T, Unavailable>,
    ) -> Result<Option<Transcript<T>>> {
        let Some(run) = self.store.run(id)? else {
            return Ok(None);
        };
        let count = run.conversations.len();
        let conversation = run
            .conversations
            .into_iter()
            .nth(index as usize)
            .ok_or_else(|| {
                Error::History(match count {
                    0 => format!("run {id} has no conversations"),
                    _ => format!(
                        "run {id} has no conversation {index}; they are numbered 0 to {}",
                        count - 1
                    ),
                })
            })?;
        let answer = match conversation.state {
            ConversationState::NotRecorded => Err(Unavailable::NotRecorded),
            ConversationState::Recorded => read(&conversation),
        };
        Ok(Some((conversation, answer)))
    }
}

impl Origin for Local {
    fn discovery(&self) -> Vec<Discovery> {
        vec![Discovery {
            name: DiscoveryName::try_from(NAME.to_string()).expect("the name is a constant"),
            state: DiscoveryState::Ok,
            reason: None,
            retry_after_seconds: None,
            missing_env: Vec::new(),
            // Read where it is, never reached for.
            last_reached: None,
            more: Continuation::Complete,
        }]
    }

    fn summaries(&self) -> Result<Vec<Summary>> {
        Ok(self
            .store
            .entries()?
            .into_iter()
            .map(|entry: Entry| entry.summary)
            .collect())
    }

    fn run(&self, id: &str) -> Result<Option<HistoryRun>> {
        self.store.run(id)
    }

    fn diff(&self, id: &str) -> Result<Option<HistoryDiff>> {
        let Some(run) = self.store.run(id)? else {
            return Ok(None);
        };
        let (patch, unavailable) = match (&run.row.diff, run.row.recorded) {
            (None, Recorded::Full) => (None, None),
            (None, Recorded::OutcomesOnly) => (None, Some(Unavailable::NotRecorded)),
            (Some(_), _) => match self.store.patch(id) {
                Ok(patch) => (Some(patch), None),
                Err(why) => (None, Some(why)),
            },
        };
        Ok(Some(HistoryDiff {
            schema_version: SchemaVersion,
            run: run.row.id,
            diff: run.row.diff,
            patch,
            unavailable,
        }))
    }

    fn conversation(&self, id: &str, index: u32) -> Result<Option<Transcript<Vec<Value>>>> {
        self.conversation_with(id, index, |c| self.reader.records(c))
    }

    fn conversation_text(&self, id: &str, index: u32) -> Result<Option<Transcript<String>>> {
        self.conversation_with(id, index, |c| self.reader.text(c))
    }

    fn usage(&self) -> Result<HistoryUsage> {
        let entries = self.store.entries()?;
        let sizes = self.store.sizes(&entries)?;
        let mut repositories = sizes
            .repositories
            .into_iter()
            .map(|(repository, (runs, bytes))| {
                Ok(RepositoryUsage {
                    repository: repository.as_deref().map(read).transpose()?,
                    runs,
                    bytes,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        repositories.sort_by(|a, b| (b.bytes, &a.repository).cmp(&(a.bytes, &b.repository)));
        let moment = |entry: Option<&Entry>| entry.map(|e| read(&e.summary.timestamp)).transpose();
        Ok(HistoryUsage {
            schema_version: SchemaVersion,
            directory: absolute(self.store.directory().to_path_buf())?,
            bytes: sizes.total,
            runs: entries.len() as u64,
            diff_bytes: sizes.diffs,
            oldest: moment(entries.last())?,
            newest: moment(entries.first())?,
            repositories,
            discovered: Vec::new(),
        })
    }

    fn prune(
        &self,
        runs: &PruneRuns,
        repository: Option<&RepositoryId>,
        mode: PruneMode,
    ) -> Result<HistoryPrune> {
        let (runs, bytes) = self.store.prune(runs, repository, mode)?;
        Ok(HistoryPrune {
            schema_version: SchemaVersion,
            runs,
            bytes,
            applied: mode,
        })
    }
}

fn absolute(path: PathBuf) -> Result<Directory> {
    let path = std::path::absolute(&path)
        .map_err(|e| crate::errors::io_err(format!("resolving {}", path.display()), e))?;
    read(&path.display().to_string())
}
