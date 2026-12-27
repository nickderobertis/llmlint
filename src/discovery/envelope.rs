//! The envelope: what surrounds a tool's own documents when a program answers, and
//! how each program stands. The same whatever is discovered.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::domain::shapes::{flag, patterned, written, Timestamp};

flag!(
    /// Whether a discovery plugin has more to give.
    Continuation,
    true: /// There is more to fetch.
    More,
    false: /// Everything there was has been fetched.
    Complete
);

patterned!(
    /// The name a discovery plugin is registered under.
    DiscoveryName,
    r"^[^\r\n]+$"
);

patterned!(
    /// An environment variable's name.
    VariableName,
    r"^[^=\s\x00]+$"
);

patterned!(
    /// How far a discovery plugin has been read: its own word, given back as it
    /// came.
    DiscoveryCursor,
    r"\S"
);

/// Whether a discovery plugin answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DiscoveryState {
    Ok,
    Unavailable,
}

/// Why a discovery plugin is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DiscoveryReason {
    /// It has not been asked yet.
    NotYetReached,
    /// Its program could not be started.
    NotStarted,
    /// It ended without answering.
    Crashed,
    /// It did not answer in time.
    TimedOut,
    /// Its answer was not the document it was asked for.
    InvalidAnswer,
    /// It speaks a `schema_version` that is not read here.
    UnsupportedVersion,
    /// It answered that its configuration is wrong.
    Config,
    /// It answered that it was refused access.
    Auth,
    /// It answered that it must wait.
    RateLimited,
    /// It answered that what it reads from is unavailable.
    Unavailable,
}

/// One registered discovery plugin: a program supplying history from somewhere
/// other than this machine's files. It never holds the plugin's own error text
/// or a variable's value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Discovery {
    /// The name it is registered under.
    pub name: DiscoveryName,
    pub state: DiscoveryState,
    /// Why it is unavailable; `null` when `ok`.
    #[serde(deserialize_with = "written")]
    pub reason: Option<DiscoveryReason>,
    /// How long it asked to be left alone.
    #[serde(deserialize_with = "written")]
    pub retry_after_seconds: Option<u64>,
    /// The names of the variables its entry asks for that are not set.
    pub missing_env: Vec<VariableName>,
    /// When it last answered; `null` if never.
    #[serde(deserialize_with = "written")]
    pub last_reached: Option<Timestamp>,
    /// Whether the last refresh stopped with more to fetch.
    pub more: Continuation,
}
/// What kept a discovery plugin from answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DiscoveryErrorKind {
    /// Its configuration is wrong.
    Config,
    /// It was refused access.
    Auth,
    /// It must wait before asking again.
    RateLimited,
    /// What it reads from is unavailable.
    Unavailable,
}

/// A discovery plugin's failure to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveryError {
    pub kind: DiscoveryErrorKind,
    /// How long to leave it alone.
    #[serde(deserialize_with = "written")]
    pub retry_after_seconds: Option<u64>,
}
