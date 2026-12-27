//! This machine's history and every discovery plugin's as one [`Origin`], for one
//! question. A plugin's part comes from what is indexed of it, but for the text of a
//! diff or a conversation, which its program is asked for.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use super::discovered::{place_rule_set, place_run, Found, Opened};
use super::documents::{
    ConversationState, DiscoveredBy, Discovery, DiscoveryReason, DiscoveryRequest,
    HistoryConversation, HistoryDiff, HistoryPrune, HistoryRun, HistoryUsage, PruneMode,
    ReadConversation, ReadDiff, ReadPart, Recorded, RepositoryId, RuleSet, RunId, SchemaVersion,
    Unavailable,
};
use super::origin::{nth_conversation, Declaration, Declared, Origin, Summary, Transcript};
use super::query::PruneRuns;
use crate::discovery::{PluginName, Sources, Unread};
use crate::errors::{Error, Result};

pub(crate) struct Everywhere<'a> {
    local: &'a dyn Origin,
    sources: &'a Sources<Found>,
    /// The one source an answer is narrowed to.
    only: Option<DiscoveredBy>,
    /// What each plugin gave, a run two gave being the first's.
    found: Vec<FoundRun>,
    by_id: HashMap<RunId, usize>,
    declarations: Vec<Declaration>,
}

/// A run as it is here, and what its plugin calls it.
struct FoundRun {
    run: HistoryRun,
    from: PluginName,
    theirs: RunId,
}

impl<'a> Everywhere<'a> {
    pub fn of(
        local: &'a dyn Origin,
        sources: &'a Sources<Found>,
        only: Option<DiscoveredBy>,
    ) -> Result<Self> {
        let mut everywhere = Everywhere {
            local,
            sources,
            only,
            found: Vec::new(),
            by_id: HashMap::new(),
            declarations: Vec::new(),
        };
        for (from, answer) in sources.indexed()? {
            for run in answer.runs {
                everywhere.add_run(&from, run);
            }
            for set in answer.rule_sets {
                everywhere.add_rule_set(&from, set);
            }
        }
        Ok(everywhere)
    }

    fn add_run(&mut self, from: &PluginName, mut run: HistoryRun) {
        let theirs = run.row.id.clone();
        place_run(from, &mut run);
        let id = run.row.id.clone();
        let found = FoundRun {
            run,
            from: from.clone(),
            theirs,
        };
        match self.by_id.get(&id) {
            // A plugin's later word on a run of its own is the better one.
            Some(at) if self.found[*at].from == *from => self.found[*at] = found,
            Some(_) => {}
            None => {
                self.by_id.insert(id, self.found.len());
                self.found.push(found);
            }
        }
    }

    /// The rules of one repository, or of files in none, as last given.
    fn add_rule_set(&mut self, from: &PluginName, mut set: RuleSet) {
        place_rule_set(from, &mut set);
        let discovered_by = DiscoveredBy::Plugin(from.clone().into());
        let ids = |set: &RuleSet| -> Vec<String> {
            let ids = set.sources.iter().map(|source| source.id.as_str());
            ids.map(String::from).collect()
        };
        let same = |known: &Declaration| {
            known.discovered_by == discovered_by
                && known.set.repository == set.repository
                && (set.repository.is_some() || ids(&known.set) == ids(&set))
        };
        match self.declarations.iter().position(same) {
            Some(at) => self.declarations[at].set = set,
            None => self.declarations.push(Declaration { discovered_by, set }),
        }
    }

    fn takes(&self, discovered_by: &DiscoveredBy) -> bool {
        self.only.as_ref().is_none_or(|only| only == discovered_by)
    }

    fn found(&self, id: &RunId) -> Option<&FoundRun> {
        self.by_id.get(id).map(|at| &self.found[*at])
    }

    /// The part `what` of a plugin's run, from its program.
    fn read<T: DeserializeOwned>(
        &self,
        found: &FoundRun,
        what: ReadPart,
        index: Option<u32>,
    ) -> std::result::Result<T, Unavailable> {
        let request = json!(DiscoveryRequest::Read {
            schema_version: SchemaVersion,
            run: found.theirs.clone(),
            what,
            index,
        });
        self.sources
            .read(&found.from, &request)
            .map(|Opened(answer)| answer)
            .map_err(why)
    }

    fn found_conversation(&self, found: &FoundRun, index: u32) -> Result<Transcript<Vec<Value>>> {
        let conversation = nth_conversation(&found.run, index)?;
        let records = match conversation.state {
            ConversationState::NotRecorded => Err(Unavailable::NotRecorded),
            ConversationState::Recorded => self
                .read(found, ReadPart::Conversation, Some(index))
                .and_then(|answer: ReadConversation| records(found, index, answer.conversation)),
        };
        Ok((conversation, records))
    }
}

/// The records of the conversation asked for, and of no other.
fn records(
    found: &FoundRun,
    index: u32,
    answer: HistoryConversation,
) -> std::result::Result<Vec<Value>, Unavailable> {
    if answer.run != found.theirs || answer.index != index {
        return Err(Unavailable::Unreadable);
    }
    match (answer.records, answer.unavailable) {
        (Some(records), None) if !records.is_empty() && records.iter().all(Value::is_object) => {
            Ok(records)
        }
        (None, Some(why)) => Err(why),
        _ => Err(Unavailable::Unreadable),
    }
}

fn why(unread: Unread) -> Unavailable {
    match unread.reason {
        DiscoveryReason::InvalidAnswer | DiscoveryReason::UnsupportedVersion => {
            Unavailable::Unreadable
        }
        _ => Unavailable::Unreachable,
    }
}

impl Origin for Everywhere<'_> {
    fn discovery(&self) -> Vec<Discovery> {
        let mut discovery = self.local.discovery();
        discovery.extend(self.sources.states());
        discovery
    }

    fn summaries(&self) -> Result<Vec<Summary>> {
        let mut summaries = self.local.summaries()?;
        if self.found.is_empty() && self.only.is_none() {
            return Ok(summaries);
        }
        let own: HashSet<RunId> = summaries.iter().map(|run| run.row.id.clone()).collect();
        summaries.retain(|run| self.takes(&run.row.discovered_by));
        // Runs under one rule list share it, which questions over many runs rely on.
        let mut lists: HashMap<Vec<_>, Arc<Declared>> = HashMap::new();
        for found in &self.found {
            let run = &found.run;
            if own.contains(&run.row.id) || !self.takes(&run.row.discovered_by) {
                continue;
            }
            let mut summary = Summary::of(run);
            summary.declared = lists
                .entry(summary.declared.rules.clone())
                .or_insert(summary.declared)
                .clone();
            summaries.push(summary);
        }
        summaries
            .sort_by_cached_key(|run| Reverse((run.row.timestamp.clone(), run.row.id.clone())));
        Ok(summaries)
    }

    fn declarations(&self) -> Result<Vec<Declaration>> {
        let mut declarations = self.local.declarations()?;
        declarations.extend(self.declarations.iter().cloned());
        declarations.retain(|declaration| self.takes(&declaration.discovered_by));
        Ok(declarations)
    }

    fn run(&self, id: &RunId) -> Result<Option<HistoryRun>> {
        Ok(match self.local.run(id)? {
            Some(run) => Some(run),
            None => self.found(id).map(|found| found.run.clone()),
        })
    }

    fn diff(&self, id: &RunId) -> Result<Option<HistoryDiff>> {
        if let Some(diff) = self.local.diff(id)? {
            return Ok(Some(diff));
        }
        let Some(found) = self.found(id) else {
            return Ok(None);
        };
        let without = |unavailable| HistoryDiff {
            schema_version: SchemaVersion,
            run: id.clone(),
            diff: found.run.row.diff.clone(),
            patch: None,
            unavailable,
        };
        Ok(Some(match (&found.run.row.diff, found.run.row.recorded) {
            (None, Recorded::Full) => without(None),
            (None, Recorded::OutcomesOnly) => without(Some(Unavailable::NotRecorded)),
            (Some(_), _) => match self.read::<ReadDiff>(found, ReadPart::Diff, None) {
                Ok(ReadDiff { diff, .. })
                    if diff.run == found.theirs
                        && diff.diff.is_some()
                        // The text, or why there is none.
                        && (diff.patch.is_some() != diff.unavailable.is_some()) =>
                {
                    HistoryDiff {
                        run: id.clone(),
                        ..diff
                    }
                }
                Ok(_) => without(Some(Unavailable::Unreadable)),
                Err(why) => without(Some(why)),
            },
        }))
    }

    fn conversation(&self, id: &RunId, index: u32) -> Result<Option<Transcript<Vec<Value>>>> {
        if let Some(conversation) = self.local.conversation(id, index)? {
            return Ok(Some(conversation));
        }
        let found = self.found(id);
        found
            .map(|found| self.found_conversation(found, index))
            .transpose()
    }

    fn conversation_text(&self, id: &RunId, index: u32) -> Result<Option<Transcript<String>>> {
        if let Some(conversation) = self.local.conversation_text(id, index)? {
            return Ok(Some(conversation));
        }
        let Some(found) = self.found(id) else {
            return Ok(None);
        };
        // The harness that writes this machine's sessions as text has no such one.
        let (conversation, records) = self.found_conversation(found, index)?;
        Ok(Some((
            conversation,
            records.map(|records| transcript(&records)),
        )))
    }

    fn usage(&self) -> Result<HistoryUsage> {
        self.local.usage()
    }

    fn prune(
        &self,
        runs: &PruneRuns,
        repository: Option<&RepositoryId>,
        mode: PruneMode,
    ) -> Result<HistoryPrune> {
        if let PruneRuns::Named(ids) = runs {
            for id in ids {
                if self.local.run(id)?.is_some() {
                    continue;
                }
                let registered = self.sources.plugins().iter().map(|plugin| &plugin.name);
                let of = self.found(id).map(|found| &found.from).or_else(|| {
                    let (name, _) = id.as_str().split_once(':')?;
                    registered.into_iter().find(|known| known.as_str() == name)
                });
                if let Some(from) = of {
                    return Err(Error::History(format!(
                        "run {} came through discovery plugin {from}, which llmlint only reads; \
                         nothing was removed. A prune removes this machine's own runs",
                        id.as_str()
                    )));
                }
            }
        }
        self.local.prune(runs, repository, mode)
    }
}

/// A plugin's records for a person to read: what was asked and answered in each.
fn transcript(records: &[Value]) -> String {
    let text = |record: &Value, key: &str| record.get(key)?.as_str().map(String::from);
    let mut out = String::new();
    for record in records {
        let said: Vec<String> = ["timestamp", "harness", "model"]
            .iter()
            .filter_map(|key| text(record, key))
            .collect();
        out.push_str(&format!("== {}\n", said.join("  ")));
        let (asked, answered) = (text(record, "prompt"), text(record, "text"));
        if asked.is_none() && answered.is_none() {
            out.push_str(&format!("{record:#}\n\n"));
            continue;
        }
        if let Some(asked) = asked {
            out.push_str(&format!("\n{}\n", asked.trim_end()));
        }
        for event in record
            .get("events")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            out.push_str(&format!("\n{event}\n"));
        }
        if let Some(answered) = answered {
            out.push_str(&format!("\n-> {}\n", answered.trim_end()));
        }
        out.push('\n');
    }
    out
}
