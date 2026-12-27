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
//! It covers this machine's own history and what every registered discovery plugin
//! gave when last refreshed: those of the environment or the user-level config, or
//! the list given to [`History::with_discovery`]. A question starts none of them
//! unless its text is asked for; [`History::refresh`] does.
//!
//! Every question reads through the internal `origin::Origin` seam, which knows
//! nothing of files: `crate::io::history` implements it for this machine, and
//! `everywhere` for all of it together.

mod answer;
mod discovered;
pub mod documents;
mod everywhere;
pub mod identity;
pub mod links;
pub(crate) mod origin;
pub mod query;
pub mod recording;
pub mod transcript;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use self::discovered::Found;
use self::documents::{
    DiscoveredBy, DiscoveredUsage, Discovery, HistoryConversation, HistoryDiff, HistoryList,
    HistoryOverview, HistoryPrune, HistoryRefresh, HistoryRule, HistoryRules, HistoryRun,
    HistoryUsage, Outcome, PatchRetention, RuleSet, RunId, SchemaVersion, Timestamp, Unavailable,
};
use self::everywhere::Everywhere;
use self::links::{link, DiffOf, LinkResolver, Linked, LinksUnavailable};
use self::origin::Origin;
use self::query::{
    Filters, PruneQuery, PruneRuns, RuleQuery, RulesQuery, RunSelector, RunsQuery, DEFAULT_DAYS,
};
use self::recording::Recording;
use self::transcript::ConversationReader;
use crate::discovery::{DiscoveryPlugin, Limits, PluginName, Sources};
use crate::domain::config::MaxRuns;
use crate::errors::{Error, Result};
use crate::io::history::local::Local;
use crate::io::history::registered::{self, ByUserLevelConfig};
use crate::io::history::store::Store;
use crate::io::history::{directory, format_timestamp, machine_directory};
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

fn no_directory() -> Error {
    Error::History(
        "no history directory could be determined (set history.dir or \
         LLMLINT_HISTORY_DIR, or name one)"
            .to_string(),
    )
}

/// One directory's history and what discovery plugins add to it, and the questions
/// they answer together.
pub struct History {
    local: Local,
    /// The plugins the caller gave, above every other layer.
    discovery: Option<Vec<DiscoveryPlugin>>,
    limits: Limits,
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
            discovery: None,
            limits: Limits::default(),
            links: Box::new(Onevcs::default()),
        })
    }

    /// The history a run from `cwd` would record into, by the settings the command
    /// line reads: the environment, the configs, then the platform's own place. Its
    /// conversations are read with the oneharness those settings name. A `named`
    /// directory stands above every layer.
    pub fn discover(cwd: &Path, named: Option<PathBuf>) -> Result<History> {
        let mut config = configfs::load_for_history(cwd)?;
        env::apply_overrides(&mut config)?;
        let directory = named
            .or_else(|| directory(&config))
            .ok_or_else(no_directory)?;
        Ok(History::open(directory)?
            .with_conversations(Oneharness::new(config.oneharness.bin.as_deref())))
    }

    /// The directory of this machine's own history, whichever repository is asked about:
    /// `LLMLINT_HISTORY_DIR`, else `history.dir` in the user-level config, else the
    /// platform's own place. It reads that one config at most, and looks in no folder
    /// for another.
    pub fn machine_directory() -> Result<PathBuf> {
        machine_directory()?.ok_or_else(no_directory)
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

    /// Answer over this machine's own history and `plugins`, in place of those the
    /// environment or the user-level config registers; none for this machine alone.
    /// What is indexed of a plugin left out stays.
    pub fn with_discovery(mut self, plugins: Vec<DiscoveryPlugin>) -> History {
        self.discovery = Some(plugins);
        self
    }

    /// Wait no longer than `limits` for a discovery plugin.
    pub fn with_discovery_limits(mut self, limits: Limits) -> History {
        self.limits = limits;
        self
    }

    /// The directory it is kept in.
    pub fn directory(&self) -> &Path {
        self.local.store.directory()
    }

    /// The plugins in force, and the index of what they gave. Where the user-level
    /// config says which those are, what is indexed of one it no longer registers is
    /// deleted first, so that whatever is asked next is the answer that drops it.
    fn sources_forgetting_taken_out(&self) -> Result<Sources<Found>> {
        // Beside the store and no part of it: a plugin's runs are not this
        // machine's, whose size and limit count what the store holds.
        let index = self.directory().join("discovery");
        let open = |plugins| Ok(Sources::open(&index, plugins)?.with_limits(self.limits));
        if let Some(plugins) = &self.discovery {
            return open(plugins.clone());
        }
        let found = registered::registered()?;
        let sources = open(found.plugins)?;
        if found.by_user_level_config == ByUserLevelConfig::Yes {
            registered::forget_taken_out(&index, &sources);
        }
        Ok(sources)
    }

    /// Where this machine's history and each discovery plugin stood when last
    /// asked, in the order they are registered.
    pub fn discovery(&self) -> Result<Vec<Discovery>> {
        let mut discovery = self.local.discovery();
        discovery.extend(self.sources_forgetting_taken_out()?.states());
        Ok(discovery)
    }

    /// The `schema_version` a discovery plugin last answered with, where that is
    /// why it is unavailable.
    pub fn answered_version(&self, plugin: &PluginName) -> Result<Option<u64>> {
        Ok(self
            .sources_forgetting_taken_out()?
            .answered_version(plugin))
    }

    /// Ask every discovery plugin, or `only` one, for what is new since it was last
    /// asked. Takes as long as the slowest does, two minutes at most, so a caller
    /// with a person waiting runs it behind its answers.
    pub fn refresh(&self, only: Option<&DiscoveredBy>) -> Result<HistoryRefresh> {
        let sources = self.sources_forgetting_taken_out()?;
        let mut discovery = Vec::new();
        if only.is_none_or(|only| *only == DiscoveredBy::Local) {
            discovery = self.local.discovery();
        }
        match only {
            None => discovery.extend(sources.refresh(None)),
            Some(DiscoveredBy::Local) => {}
            Some(DiscoveredBy::Plugin(_)) => {
                discovery.extend(sources.refresh(Some(registered_name(&sources, only)?)));
            }
        }
        Ok(HistoryRefresh {
            schema_version: SchemaVersion,
            discovery,
        })
    }

    /// The refresh option of every question: [`Self::refresh`], then this history to
    /// ask, as in `history.refreshed(None)?.runs(&query)`.
    pub fn refreshed(&self, only: Option<&DiscoveredBy>) -> Result<&History> {
        self.refresh(only)?;
        Ok(self)
    }

    /// Give `ask` all of it, or the part that came through `only`.
    fn over<T>(
        &self,
        only: Option<&DiscoveredBy>,
        ask: impl FnOnce(&dyn Origin) -> Result<T>,
    ) -> Result<T> {
        let sources = self.sources_forgetting_taken_out()?;
        if let Some(DiscoveredBy::Plugin(_)) = only {
            registered_name(&sources, only)?;
        }
        ask(&Everywhere::of(&self.local, &sources, only.cloned())?)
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
        self.over(filters.discovered_by.as_ref(), |origin| {
            answer::overview(origin, filters, &default_since())
        })
    }

    /// A page of runs.
    pub fn runs(&self, query: &RunsQuery) -> Result<Answer<HistoryList>> {
        let list = self.over(query.filters.discovered_by.as_ref(), |origin| {
            answer::runs(origin, query, &default_since())
        })?;
        Ok(self.linked(list))
    }

    /// One run whole. Here and below, `latest` is the most recent run.
    pub fn run(&self, id: &RunSelector) -> Result<Answer<HistoryRun>> {
        let run = self.on(id, |origin, id| origin.run(id))?;
        Ok(self.linked(run))
    }

    /// The change one run judged, with its text.
    pub fn diff(&self, id: &RunSelector) -> Result<Answer<HistoryDiff>> {
        let (mut document, run) = self.on(id, |origin, id| {
            // The run first, so that nothing is asked for one that is not there.
            let Some(run) = origin.run(id)? else {
                return Ok(None);
            };
            Ok(origin.diff(id)?.map(|diff| (diff, run)))
        })?;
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
        let rules = self.over(query.filters.discovered_by.as_ref(), |origin| {
            answer::rules(origin, query, &default_since())
        })?;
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
        let (rule, outcomes) = self.over(query.filters.discovered_by.as_ref(), |origin| {
            answer::rule(origin, query, &default_since())
        })?;
        Ok((self.linked(rule), outcomes))
    }

    /// The disk this machine's history takes, and apart from it what is indexed of
    /// each discovery plugin.
    pub fn usage(&self) -> Result<HistoryUsage> {
        let discovered = self.sources_forgetting_taken_out()?.bytes().into_iter();
        Ok(HistoryUsage {
            discovered: discovered
                .map(|(name, bytes)| DiscoveredUsage {
                    name: name.into(),
                    bytes,
                })
                .collect(),
            ..self.local.usage()?
        })
    }

    /// Remove runs of this machine, or count what that would remove. Naming one that
    /// came through a discovery plugin is refused: llmlint only reads those.
    pub fn prune(&self, query: &PruneQuery) -> Result<HistoryPrune> {
        let prune =
            |origin: &dyn Origin| origin.prune(&query.runs, query.repository.as_ref(), query.mode);
        match &query.runs {
            PruneRuns::Named(_) => self.over(None, prune),
            _ => prune(&self.local),
        }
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
        let answer = self.over(None, |origin| {
            let run = match id {
                RunSelector::Id(id) => Some(id.clone()),
                RunSelector::Latest => origin.summaries()?.into_iter().next().map(|run| run.row.id),
            };
            Ok(run.map(|run| ask(origin, &run)).transpose()?.flatten())
        })?;
        answer.ok_or_else(|| {
            Error::NotRecorded(format!(
                "no run with id \"{id}\" in {} (list runs with `llmlint history runs`)",
                self.directory().display()
            ))
        })
    }
}

/// The plugin `asked` names, which must be registered.
fn registered_name<'a>(
    sources: &'a Sources<Found>,
    asked: Option<&DiscoveredBy>,
) -> Result<&'a PluginName> {
    let asked = asked.cloned().map(String::from).unwrap_or_default();
    let mut names = sources.plugins().iter().map(|plugin| &plugin.name);
    names
        .clone()
        .find(|name| name.as_str() == asked)
        .ok_or_else(|| {
            let known: Vec<&str> = std::iter::once("local")
                .chain(names.by_ref().map(PluginName::as_str))
                .collect();
            Error::History(format!(
                "no discovery plugin is registered as {asked:?}; history is discovered by: {}",
                known.join(", ")
            ))
        })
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
