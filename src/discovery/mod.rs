//! Asking programs somebody else wrote for documents, and keeping what they answer.
//!
//! A *discovery plugin* is a program registered by name. It is started once for
//! each request, reads one JSON document on standard input, writes one on standard
//! output and exits 0. Everything about that is here and is the same whatever is
//! discovered: starting the program, the environment and time it gets, the
//! envelope around its answer, and the index of what it gave. What is discovered
//! is a type of the caller's own, its [`Discovered`]:
//!
//! ```no_run
//! use llmlint::discovery::{Discovered, DiscoveryPlugin, Invalid, Sources};
//! use serde::{Deserialize, Serialize};
//!
//! #[derive(Serialize, Deserialize)]
//! struct Notes { notes: Vec<String> }
//!
//! impl Discovered for Notes {
//!     fn check(&self) -> Result<(), Invalid> { Ok(()) }
//! }
//!
//! let plugin: DiscoveryPlugin = serde_json::from_str(
//!     r#"{"name": "elsewhere", "command": ["/srv/example/notes"]}"#,
//! )?;
//! let sources = Sources::<Notes>::open("/srv/example/index".as_ref(), vec![plugin])?;
//! sources.refresh(None);
//! for (plugin, answer) in sources.indexed()? {
//!     println!("{plugin}: {} notes", answer.notes.len());
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! A plugin only reads: no request asks it to change anything.

mod envelope;
mod plugin;

use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub use self::envelope::*;
pub(crate) use self::plugin::check;
pub use self::plugin::{DiscoveryPlugin, PluginName};
use crate::domain::shapes::{Timestamp, SCHEMA_VERSION};
use crate::errors::Result;
use crate::io::discovery::index::{Index, Kept};
use crate::io::discovery::program;
pub use crate::io::discovery::{end_running, ProgramTree};
use crate::io::history::format_timestamp;

/// The most an answer may hold, in bytes.
pub const MOST_BYTES: usize = 64_000_000;

/// How long programs may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// For one request, after which the program and all it started are ended.
    pub request: Duration,
    /// For one refresh of one plugin, however many requests that takes.
    pub refresh: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            request: Duration::from_secs(30),
            refresh: Duration::from_secs(2 * 60),
        }
    }
}

/// Why an answer whose every member has the right form is refused all the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid(pub String);

/// One tool's own part of an answer to `discover`: its documents, beside the
/// envelope's `cursor`, `more` and `error`. An answer is taken whole or not at all.
pub trait Discovered: Serialize + DeserializeOwned {
    /// What the type itself cannot refuse.
    fn check(&self) -> std::result::Result<(), Invalid>;
}

/// Why a program gave nothing usable. It holds nothing the program wrote but the
/// kind of its error and how long it asked to be left alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unread {
    pub reason: DiscoveryReason,
    pub retry_after_seconds: Option<u64>,
    /// The variables its entry names that are not set.
    pub missing_env: Vec<VariableName>,
    /// The `schema_version` it answered with, where that is why.
    pub answered_version: Option<u64>,
}

impl From<DiscoveryReason> for Unread {
    fn from(reason: DiscoveryReason) -> Self {
        Unread {
            reason,
            retry_after_seconds: None,
            missing_env: Vec::new(),
            answered_version: None,
        }
    }
}

impl From<DiscoveryError> for Unread {
    fn from(error: DiscoveryError) -> Self {
        let reason = match error.kind {
            DiscoveryErrorKind::Config => DiscoveryReason::Config,
            DiscoveryErrorKind::Auth => DiscoveryReason::Auth,
            DiscoveryErrorKind::RateLimited => DiscoveryReason::RateLimited,
            DiscoveryErrorKind::Unavailable => DiscoveryReason::Unavailable,
        };
        Unread {
            retry_after_seconds: error.retry_after_seconds,
            ..reason.into()
        }
    }
}

/// Registered plugins and the index of what each has given.
#[derive(Debug)]
pub struct Sources<D: Discovered> {
    index: Index,
    plugins: Vec<DiscoveryPlugin>,
    limits: Limits,
    documents: PhantomData<fn() -> D>,
}

/// What a whole answer to `discover` holds beside a tool's own documents.
#[derive(Deserialize)]
struct Progress {
    #[serde(deserialize_with = "crate::domain::shapes::written")]
    cursor: Option<DiscoveryCursor>,
    more: Continuation,
}

impl<D: Discovered> Sources<D> {
    /// `plugins`, indexed in the directory `index`, which need not exist yet and
    /// must be this tool's alone.
    pub fn open(index: &Path, plugins: Vec<DiscoveryPlugin>) -> Result<Self> {
        check(&plugins).map_err(crate::errors::Error::DiscoveryEntry)?;
        Ok(Sources {
            index: Index::at(index),
            plugins,
            limits: Limits::default(),
            documents: PhantomData,
        })
    }

    /// Wait no longer than `limits`.
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// The plugins, in the order given.
    pub fn plugins(&self) -> &[DiscoveryPlugin] {
        &self.plugins
    }

    /// Ask every plugin, or `only` one, for what is new, all side by side. Each
    /// whole answer is indexed as it arrives. Gives how each one asked now stands.
    pub fn refresh(&self, only: Option<&PluginName>) -> Vec<Discovery> {
        let asked: Vec<&DiscoveryPlugin> = self
            .plugins
            .iter()
            .filter(|plugin| only.is_none_or(|name| plugin.name == *name))
            .collect();
        thread::scope(|scope| {
            let running: Vec<_> = asked
                .iter()
                .map(|plugin| scope.spawn(|| self.refresh_one(plugin)))
                .collect();
            for refresh in running {
                if let Err(panic) = refresh.join() {
                    std::panic::resume_unwind(panic);
                }
            }
        });
        asked.iter().map(|plugin| self.state(plugin)).collect()
    }

    fn refresh_one(&self, plugin: &DiscoveryPlugin) {
        if let Err(e) = self.fetch(plugin) {
            // Only this machine's own disk fails here; the plugin's state stays as
            // it was, since nothing it did changed it.
            eprintln!(
                "warning: what discovery plugin {} gave could not be kept: {e}",
                plugin.name
            );
        }
    }

    fn fetch(&self, plugin: &DiscoveryPlugin) -> Result<()> {
        let started = Instant::now();
        let mut standing = self.index.starting_point(&plugin.name)?;
        let mut answered = false;
        loop {
            let left = self.limits.refresh.saturating_sub(started.elapsed());
            if answered && left.is_zero() {
                return Ok(());
            }
            let within = left.min(self.limits.request);
            let request = json!({
                "schema_version": SCHEMA_VERSION,
                "request": "discover",
                "cursor": standing.cursor,
            });
            let answer = self.ask(plugin, &request, within).and_then(discovered::<D>);
            let (documents, progress) = match answer {
                Ok(answer) => answer,
                // The refresh's own time ran out and not the plugin's: what it gave
                // already says there is more.
                Err(why)
                    if answered
                        && why.reason == DiscoveryReason::TimedOut
                        && within < self.limits.request =>
                {
                    return Ok(());
                }
                Err(why) => return self.index.failed(&plugin.name, why),
            };
            answered = true;
            let moved = progress.cursor.is_some() && progress.cursor != standing.cursor;
            let next = (progress.cursor, progress.more, now());
            standing = match self.index.keep(&plugin.name, &standing, next, &documents)? {
                Kept::Kept(standing) if !moved || standing.more == Continuation::Complete => {
                    return Ok(())
                }
                Kept::Kept(standing) => standing,
                // Another refresh got here first; go on from where it left off.
                Kept::Overtaken(standing) => standing,
            };
        }
    }

    /// How each plugin stood when it was last asked. Starts nothing.
    pub fn states(&self) -> Vec<Discovery> {
        self.plugins
            .iter()
            .map(|plugin| self.state(plugin))
            .collect()
    }

    fn state(&self, plugin: &DiscoveryPlugin) -> Discovery {
        let standing = self.index.standing(&plugin.name);
        let failure = standing.failure;
        Discovery {
            name: plugin.name.clone().into(),
            state: match failure {
                None => DiscoveryState::Ok,
                Some(_) => DiscoveryState::Unavailable,
            },
            reason: failure.as_ref().map(|why| why.reason),
            retry_after_seconds: failure.as_ref().and_then(|why| why.retry_after_seconds),
            missing_env: failure.map(|why| why.missing_env).unwrap_or_default(),
            last_reached: standing.last_reached,
            more: standing.more,
        }
    }

    /// The `schema_version` a plugin last answered with, where that is why it is
    /// unavailable.
    pub fn answered_version(&self, name: &PluginName) -> Option<u64> {
        self.index.standing(name).failure?.answered_version
    }

    /// Every whole answer indexed: each plugin's in the order they came, the
    /// plugins in the order given.
    pub fn indexed(&self) -> Result<Vec<(PluginName, D)>> {
        let mut answers = Vec::new();
        for plugin in &self.plugins {
            for documents in self.index.answers(&plugin.name) {
                answers.push((plugin.name.clone(), documents));
            }
        }
        Ok(answers)
    }

    // llmlint: ignore-block[invalid_states_unrepresentable] this signature is a contract shared with the programs being written against it, which build their request as a `Value`; one that is no object is refused as the first thing done with it
    /// What plugin `from` answers `request`, an object, which is sent as it is but for
    /// its `schema_version`. Nothing of the answer is indexed.
    pub fn read<T: DeserializeOwned>(
        &self,
        from: &PluginName,
        request: &Value,
    ) -> std::result::Result<T, Unread> {
        let plugin = self
            .plugins
            .iter()
            .find(|plugin| plugin.name == *from)
            .ok_or(DiscoveryReason::NotStarted)?;
        // Nothing else is a request, so there is nothing to start a program for.
        let mut request = request
            .as_object()
            .cloned()
            .ok_or(DiscoveryReason::NotStarted)?;
        request.insert("schema_version".to_string(), json!(SCHEMA_VERSION));
        let answer = self.ask(plugin, &request.into(), self.limits.request)?;
        serde_json::from_value(answer).map_err(|_| DiscoveryReason::InvalidAnswer.into())
    }
    // llmlint: ignore-end[invalid_states_unrepresentable]

    /// The disk each plugin's part of the index takes.
    pub fn bytes(&self) -> Vec<(PluginName, u64)> {
        self.plugins
            .iter()
            .map(|plugin| {
                // One that cannot be measured is one that is not there.
                let bytes = self.index.bytes(&plugin.name).unwrap_or(0);
                (plugin.name.clone(), bytes)
            })
            .collect()
    }

    /// Remove everything indexed from `name`, whether or not it is registered.
    pub fn forget(&self, name: &PluginName) -> Result<()> {
        self.index.forget(name)
    }

    /// One request and its answer, the envelope read off it.
    fn ask(
        &self,
        plugin: &DiscoveryPlugin,
        request: &Value,
        within: Duration,
    ) -> std::result::Result<Value, Unread> {
        let said = program::ask(plugin, request.to_string(), within, MOST_BYTES)?;
        let answer: Value =
            serde_json::from_slice(&said).map_err(|_| DiscoveryReason::InvalidAnswer)?;
        match answer.get("schema_version").and_then(Value::as_u64) {
            Some(SCHEMA_VERSION) => {}
            Some(other) => {
                return Err(Unread {
                    answered_version: Some(other),
                    ..DiscoveryReason::UnsupportedVersion.into()
                })
            }
            None => return Err(DiscoveryReason::InvalidAnswer.into()),
        }
        match answer.get("error") {
            None => Ok(answer),
            Some(error) => Err(serde_json::from_value::<DiscoveryError>(error.clone())
                .map_or(DiscoveryReason::InvalidAnswer.into(), Unread::from)),
        }
    }
}

/// A tool's documents and the envelope's own members, from an answer to `discover`.
fn discovered<D: Discovered>(answer: Value) -> std::result::Result<(D, Progress), Unread> {
    let invalid = |_| Unread::from(DiscoveryReason::InvalidAnswer);
    let progress = Progress::deserialize(&answer).map_err(invalid)?;
    let documents: D = serde_json::from_value(answer).map_err(invalid)?;
    documents
        .check()
        .map_err(|_| DiscoveryReason::InvalidAnswer)?;
    Ok((documents, progress))
}

fn now() -> Timestamp {
    Timestamp::try_from(format_timestamp(SystemTime::now()))
        .expect("a formatted moment is a timestamp")
}

/// Where a plugin's program is started: the user's home, never the directory the
/// caller happens to stand in, which may be a repository somebody else wrote. With no
/// home there is nowhere to start one.
pub(crate) fn starting_directory() -> Option<PathBuf> {
    std::env::home_dir().filter(|home| home.is_dir())
}
