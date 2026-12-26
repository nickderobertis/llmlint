//! What llmlint keeps of its runs, and the questions it answers about them: the
//! library behind `llmlint history` and `llmlint rules --all`.
//!
//! Open a [`History`] on a directory and ask it. Each question has one method,
//! which gives the document of [`documents`] the command of that name prints:
//!
//! ```no_run
//! use llmlint::history::{query::RunsQuery, History};
//!
//! let history = History::open("/srv/example/history")?;
//! for run in history.runs(&RunsQuery::default())?.document.rows {
//!     println!("{} {}", run.timestamp.as_str(), run.id.as_str());
//! }
//! # Ok::<(), llmlint::errors::Error>(())
//! ```
//!
//! Every question reads through the internal `origin::Origin` seam, which knows
//! nothing of files; `crate::io::history` is its one implementation.

mod answer;
pub mod documents;
pub mod identity;
pub mod links;
pub(crate) mod origin;
pub mod query;
pub mod recording;
pub mod transcript;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use self::documents::{
    HistoryConversation, HistoryDiff, HistoryList, HistoryOverview, HistoryPrune, HistoryRule,
    HistoryRules, HistoryRun, HistoryUsage, Outcome, PatchRetention, RuleSet, RunId, SchemaVersion,
    Timestamp, Unavailable,
};
use self::links::{link, DiffOf, LinkResolver, Linked, LinksUnavailable};
use self::origin::Origin;
use self::query::{
    Filters, PruneQuery, RuleQuery, RulesQuery, RunSelector, RunsQuery, DEFAULT_DAYS,
};
use self::recording::Recording;
use self::transcript::ConversationReader;
use crate::domain::config::MaxRuns;
use crate::errors::{Error, Result};
use crate::io::history::local::Local;
use crate::io::history::store::Store;
use crate::io::history::{directory, format_timestamp};
use crate::io::onevcs::Onevcs;
use crate::io::transcripts::Oneharness;
use crate::io::{configfs, env, rule_set};

/// The first `onevcs` whose `link` command turns an answer's facts into addresses.
pub const MIN_ONEVCS: &str = "0.80.0";

/// A document, and why its addresses are all `null` where nothing could give them.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer<T> {
    pub document: T,
    pub links_unavailable: Option<LinksUnavailable>,
}

/// One directory's history, and the questions it answers.
pub struct History {
    local: Local,
    links: Box<dyn LinkResolver>,
}

impl History {
    /// The history kept in `directory`, which need not exist yet: it then answers
    /// as an empty one.
    pub fn open(directory: impl Into<PathBuf>) -> Result<History> {
        Ok(History {
            local: Local {
                store: Store::open(&directory.into())?,
                reader: Box::new(Oneharness::new(None)),
            },
            links: Box::new(Onevcs::default()),
        })
    }

    /// The history a run from `cwd` would record into, by the settings the command
    /// line reads: the environment, the configs, then the platform's own place. Its
    /// conversations are read with the oneharness those settings name. A `named`
    /// directory stands above every layer.
    pub fn discover(cwd: &Path, named: Option<PathBuf>) -> Result<History> {
        // Past runs stay readable where no config, or a broken one, is.
        let mut config = configfs::load(&[], cwd)
            .map(|loaded| loaded.config)
            .unwrap_or_default();
        env::apply_overrides(&mut config)?;
        let directory = named.or_else(|| directory(&config)).ok_or_else(|| {
            Error::History(
                "no history directory could be determined (set history.dir or \
                 LLMLINT_HISTORY_DIR, or name one)"
                    .to_string(),
            )
        })?;
        Ok(History::open(directory)?
            .with_conversations(Oneharness::new(config.oneharness.bin.as_deref())))
    }

    /// Resolve addresses with `links`.
    pub fn with_links(mut self, links: impl LinkResolver + 'static) -> History {
        self.links = Box::new(links);
        self
    }

    /// Read conversations with `reader`.
    pub fn with_conversations(mut self, reader: impl ConversationReader + 'static) -> History {
        self.local.reader = Box::new(reader);
        self
    }

    /// The directory it is kept in.
    pub fn directory(&self) -> &Path {
        self.local.store.directory()
    }

    fn origin(&self) -> &dyn Origin {
        &self.local
    }

    fn linked<T: Linked>(&self, mut document: T) -> Answer<T> {
        let links_unavailable = link(&mut document, self.links.as_ref());
        Answer {
            document,
            links_unavailable,
        }
    }

    /// Every rule the configs a run from `cwd` would load declare; `configs`
    /// replaces discovering them. Needs no recorded run.
    pub fn rule_set(&self, cwd: &Path, configs: &[PathBuf]) -> Result<Answer<RuleSet>> {
        declared_rules(cwd, configs, self.links.as_ref())
    }

    /// Every repository recorded, and what its runs add up to.
    pub fn overview(&self, filters: &Filters) -> Result<HistoryOverview> {
        answer::overview(self.origin(), filters, &default_since())
    }

    /// A page of runs.
    pub fn runs(&self, query: &RunsQuery) -> Result<Answer<HistoryList>> {
        let list = answer::runs(self.origin(), query, &default_since())?;
        Ok(self.linked(list))
    }

    /// One run whole. Here and below, `latest` is the most recent run.
    pub fn run(&self, id: &RunSelector) -> Result<Answer<HistoryRun>> {
        let run = self.on(id, |origin, id| origin.run(id))?;
        Ok(self.linked(run))
    }

    /// The change one run judged, with its text.
    pub fn diff(&self, id: &RunSelector) -> Result<Answer<HistoryDiff>> {
        let mut document = self.on(id, |origin, id| origin.diff(id))?;
        let run = self.on(&document.run.clone().into(), |origin, id| origin.run(id))?;
        let links_unavailable = link(
            &mut DiffOf(run.row.repository.as_ref(), &mut document),
            self.links.as_ref(),
        );
        Ok(Answer {
            document,
            links_unavailable,
        })
    }

    /// The whole transcript behind a verdict: conversation `index` of a run.
    pub fn conversation(&self, id: &RunSelector, index: u32) -> Result<HistoryConversation> {
        let (run, (conversation, records)) = self.on(id, |origin, id| {
            let read = origin.conversation(id, index)?;
            Ok(read.map(|read| (id.clone(), read)))
        })?;
        let (records, unavailable): (Option<Vec<Value>>, _) = match records {
            Ok(records) => (Some(records), None),
            Err(why) => (None, Some(why)),
        };
        Ok(HistoryConversation {
            schema_version: SchemaVersion,
            run,
            index,
            conversation,
            records,
            unavailable,
        })
    }

    /// The same transcript as its harness writes it for a person, or why there is
    /// none.
    pub fn conversation_text(
        &self,
        id: &RunSelector,
        index: u32,
    ) -> Result<std::result::Result<String, Unavailable>> {
        let (_, text) = self.on(id, |origin, id| origin.conversation_text(id, index))?;
        Ok(text)
    }

    /// A page of rules, with how each has fared.
    pub fn rules(&self, query: &RulesQuery) -> Result<Answer<HistoryRules>> {
        let rules = answer::rules(self.origin(), query, &default_since())?;
        Ok(self.linked(rules))
    }

    /// One rule's history.
    pub fn rule(&self, query: &RuleQuery) -> Result<Answer<HistoryRule>> {
        Ok(self.rule_with_outcomes(query)?.0)
    }

    /// One rule's history, and beside its page every outcome the counts cover,
    /// newest first.
    pub fn rule_with_outcomes(
        &self,
        query: &RuleQuery,
    ) -> Result<(Answer<HistoryRule>, Vec<Outcome>)> {
        let (rule, outcomes) = answer::rule(self.origin(), query, &default_since())?;
        Ok((self.linked(rule), outcomes))
    }

    /// The disk the history takes.
    pub fn usage(&self) -> Result<HistoryUsage> {
        self.origin().usage()
    }

    /// Remove runs, or count what that would remove.
    pub fn prune(&self, query: &PruneQuery) -> Result<HistoryPrune> {
        self.origin()
            .prune(&query.runs, query.repository.as_ref(), query.mode)
    }

    /// Keep one run, and remove the oldest of its repository beyond `limit`.
    /// Returns its id. This is how a `lint` records itself.
    pub fn record(
        &self,
        recording: &Recording,
        diffs: PatchRetention,
        limit: MaxRuns,
    ) -> Result<RunId> {
        self.local.store.record(recording, diffs, limit)
    }

    /// What `ask` gives for run `id`.
    fn on<T>(
        &self,
        id: &RunSelector,
        ask: impl Fn(&dyn Origin, &RunId) -> Result<Option<T>>,
    ) -> Result<T> {
        let origin = self.origin();
        let run = match id {
            RunSelector::Id(id) => Some(id.clone()),
            RunSelector::Latest => origin.summaries()?.into_iter().next().map(|run| run.row.id),
        };
        let answer = run.map(|run| ask(origin, &run)).transpose()?.flatten();
        answer.ok_or_else(|| {
            Error::History(format!(
                "no run with id \"{id}\" in {} (list runs with `llmlint history runs`)",
                self.directory().display()
            ))
        })
    }
}

/// What [`History::rule_set`] answers, for a caller with no history to open.
pub fn declared_rules(
    cwd: &Path,
    configs: &[PathBuf],
    links: &dyn LinkResolver,
) -> Result<Answer<RuleSet>> {
    let mut document = rule_set::declared(cwd, configs)?;
    let links_unavailable = link(&mut document, links);
    Ok(Answer {
        document,
        links_unavailable,
    })
}

/// The first second an answer covers when a question names no dates.
fn default_since() -> Timestamp {
    let days = Duration::from_secs(DEFAULT_DAYS * 24 * 60 * 60);
    let since = SystemTime::now().checked_sub(days);
    Timestamp::try_from(format_timestamp(since.unwrap_or(SystemTime::UNIX_EPOCH)))
        .expect("a formatted moment is a timestamp")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_readme_names_the_onevcs_links_need() {
        let readme = include_str!("../../README.md");
        assert!(readme.contains(&format!(
            "[onevcs](https://github.com/nickderobertis/onevcs) {MIN_ONEVCS} or later"
        )));
    }
}
