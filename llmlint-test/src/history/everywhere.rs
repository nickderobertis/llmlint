//! This machine's suite runs and every discovery plugin's as one [`Origin`], for one
//! question. A plugin's part comes from what is indexed of it, but for the lint run
//! behind a case, which its program is asked for.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use llmlint::discovery::{PluginName, Sources};
use llmlint::history::documents::{HistoryConversation, HistoryDiff, HistoryRun};

use serde_json::{json, Value};

use super::discovered::{place, place_document, Found, Opened};
use super::origin::{LintAnswer, Origin, Recorded, Summary};
use crate::documents::{
    CaseRun, DiscoveredBy, Discovery, LintPart, LintUnavailable, SchemaVersion, SuiteId,
    TestDiscoveryRequest, TestLint, TestRead,
};
use crate::error::Result;
use crate::names::CaseName;

pub(crate) struct Everywhere<'a> {
    local: &'a dyn Origin,
    sources: &'a Sources<Found>,
    /// The one source an answer is narrowed to.
    only: Option<DiscoveredBy>,
    /// What each plugin gave, a suite run two gave being the first's.
    found: BTreeMap<SuiteId, (PluginName, Recorded)>,
}

impl<'a> Everywhere<'a> {
    pub fn of(
        local: &'a dyn Origin,
        sources: &'a Sources<Found>,
        only: Option<DiscoveredBy>,
    ) -> Result<Self> {
        let mut found: BTreeMap<SuiteId, (PluginName, Recorded)> = BTreeMap::new();
        for (from, answer) in sources.indexed()? {
            for mut recorded in answer.recorded() {
                let id = recorded.suite.row.id.clone();
                // A plugin's later word on a suite run of its own is the better one.
                if found.get(&id).is_none_or(|(known, _)| *known == from) {
                    place(&from, &mut recorded);
                    found.insert(id, (from.clone(), recorded));
                }
            }
        }
        Ok(Everywhere {
            local,
            sources,
            only,
            found,
        })
    }

    fn takes(&self, discovered_by: &DiscoveredBy) -> bool {
        self.only.as_ref().is_none_or(|only| only == discovered_by)
    }

    /// The plugin suite run `id` came through, had this machine none of that id.
    pub fn plugin_of(&self, id: &SuiteId) -> Option<&PluginName> {
        self.found.get(id).map(|(from, _)| from)
    }

    /// Suite run `id` as this machine has it. A damaged record of one a plugin gave too
    /// is no reason to have neither, as no list has it.
    fn own(&self, id: &SuiteId) -> Result<Option<Recorded>> {
        match self.local.suite(id) {
            Err(_) if self.found.contains_key(id) => Ok(None),
            own => own,
        }
    }

    /// Part `what` of `case`'s lint run, from the program of plugin `from`; `None`
    /// where it gives no such thing.
    fn read(
        &self,
        from: &PluginName,
        suite: &SuiteId,
        case: &CaseRun,
        what: LintPart,
        index: Option<u32>,
    ) -> Option<LintAnswer> {
        let request = json!(TestDiscoveryRequest::Read {
            schema_version: SchemaVersion,
            suite: suite.clone(),
            case: case.name.clone(),
            what,
            index,
        });
        let Opened(TestRead { lint, .. }) = self.sources.read(from, &request).ok()?;
        if (&lint.suite, &lint.case, lint.what) != (suite, &case.name, what) {
            return None;
        }
        given(from, lint, case, index)
    }
}

/// What `lint` gives of `case`'s lint run: the one part asked for, or why there is
/// none.
fn given(
    from: &PluginName,
    lint: TestLint,
    case: &CaseRun,
    index: Option<u32>,
) -> Option<LintAnswer> {
    let run = lint.run.map(|run| run.0);
    let diff = lint.diff.map(|diff| diff.0);
    let conversation = lint.conversation.map(|conversation| conversation.0);
    let document = match (lint.what, run, diff, conversation, lint.unavailable) {
        (_, None, None, None, Some(why)) => return Some(LintAnswer::Unavailable(why, lint.needs)),
        (LintPart::Run, Some(run), None, None, None) => run,
        (LintPart::Diff, None, Some(diff), None, None) => diff,
        (LintPart::Conversation, None, None, Some(conversation), None) => conversation,
        _ => return None,
    };
    let mut document = Value::Object(document);
    // Held to llmlint's own shape, of the lint run asked for, then given as it came.
    let (told, at) = match lint.what {
        LintPart::Run => (read_as::<HistoryRun>(&document)?.row.id, None),
        LintPart::Diff => (read_as::<HistoryDiff>(&document)?.run, None),
        LintPart::Conversation => {
            let told = read_as::<HistoryConversation>(&document)?;
            (told.run, Some(told.index))
        }
    };
    if case.lint_run.as_ref() != Some(&told) || at != index {
        return None;
    }
    place_document(from, &mut document);
    match document {
        Value::Object(document) => Some(LintAnswer::Document(document)),
        _ => None,
    }
}

fn read_as<T: serde::de::DeserializeOwned>(document: &Value) -> Option<T> {
    T::deserialize(document).ok()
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
        let own: BTreeSet<SuiteId> = summaries.iter().map(|s| s.row.id.clone()).collect();
        summaries.retain(|suite| self.takes(&suite.row.discovered_by));
        for (id, (_, recorded)) in &self.found {
            if !own.contains(id) && self.takes(&recorded.suite.row.discovered_by) {
                // Its documents name no session, so none leads to it.
                summaries.push(Summary::of(recorded, &BTreeMap::new()));
            }
        }
        summaries.sort_by_cached_key(|s| Reverse((s.row.started.clone(), s.row.id.clone())));
        Ok(summaries)
    }

    fn suite(&self, id: &SuiteId) -> Result<Option<Recorded>> {
        Ok(match self.own(id)? {
            Some(recorded) => Some(recorded),
            None => self.found.get(id).map(|(_, recorded)| recorded.clone()),
        })
    }

    fn lint(
        &self,
        suite: &SuiteId,
        case: &CaseName,
        what: LintPart,
        index: Option<u32>,
    ) -> Result<LintAnswer> {
        let Some((from, recorded)) = self.found.get(suite) else {
            return self.local.lint(suite, case, what, index);
        };
        if self.own(suite)?.is_some() {
            return self.local.lint(suite, case, what, index);
        }
        let run = recorded.suite.cases.iter().find(|run| run.name == *case);
        Ok(run
            .and_then(|run| self.read(from, suite, run, what, index))
            .unwrap_or(LintAnswer::Unavailable(LintUnavailable::Unreachable, None)))
    }
}

/// A transcript of `records` for a person to read: what was asked and answered in
/// each. The harness that writes this machine's sessions as text has no such one.
pub(crate) fn transcript(records: &[Value]) -> String {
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
        let events = record.get("events").and_then(Value::as_array);
        for event in events.into_iter().flatten() {
            out.push_str(&format!("\n{event}\n"));
        }
        if let Some(answered) = answered {
            out.push_str(&format!("\n-> {}\n", answered.trim_end()));
        }
        out.push('\n');
    }
    out
}
