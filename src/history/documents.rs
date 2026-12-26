//! The documents llmlint's rules, runs and rule history are written in: the one
//! declaration of each, whose JSON Schema `llmlint schema` prints, the goldens
//! under `tests/fixtures/document_schemas/` pin (regenerate with
//! `LLMLINT_UPDATE_SCHEMA=1 cargo test -p llmlint history::documents`), and
//! `sdks/typescript` generates its types from.
//!
//! What holds for all of them:
//!
//! - One JSON object, with [`SchemaVersion`] as `schema_version`.
//! - A fact that was never recorded is `null`, and its key is still written: a
//!   missing key is refused, never read as `null`.
//! - A reader ignores members it does not know. A new member is optional, with
//!   its default stated (`#[serde(default, skip_serializing_if = …)]` keeps it
//!   out of the schema's `required`); any other change raises `schema_version`.
//!
//! Nothing here knows of rule tests: llmlint-test declares its own documents.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::LazyLock;

use schemars::generate::SchemaSettings;
use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Value};

use crate::domain::config::Relevance;
use crate::domain::rule_listing::{AgentName, RuleName};

/// The version every document is at.
pub const SCHEMA_VERSION: u64 = 1;

/// A document's `schema_version`: always [`SCHEMA_VERSION`], so a document of
/// another version is refused where it is read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SchemaVersion;

impl Serialize for SchemaVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(SCHEMA_VERSION)
    }
}

impl<'de> Deserialize<'de> for SchemaVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u64::deserialize(deserializer)? {
            SCHEMA_VERSION => Ok(SchemaVersion),
            other => Err(de::Error::custom(format!(
                "schema_version is {other}; only {SCHEMA_VERSION} is read here"
            ))),
        }
    }
}

impl JsonSchema for SchemaVersion {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "SchemaVersion".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "integer", "const": SCHEMA_VERSION})
    }
}

/// Read a key that must be written, `null` included: serde reads a missing
/// `Option` as `None` unless the field names its own reader.
fn written<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(deserializer)
}

/// A string held to one pattern, which is both its check and its JSON Schema.
/// Patterns keep to what `fancy-regex` and ECMA-262 read alike.
/// Its values compare as text; the `unordered` form leaves that to the type.
macro_rules! patterned {
    ($(#[doc = $doc:literal])+ $name:ident, $pattern:expr) => {
        patterned!(
            unordered: #[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
            $(#[doc = $doc])+ $name, $pattern
        );
    };
    (
        unordered: $(#[derive($($derived:ident),+)])?
        $(#[doc = $doc:literal])+ $name:ident, $pattern:expr
    ) => {
        $(#[doc = $doc])+
        $(#[derive($($derived),+)])?
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// The text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(text: String) -> Result<Self, String> {
                static PATTERN: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
                    fancy_regex::Regex::new($pattern).expect("the pattern is a constant")
                });
                if PATTERN.is_match(&text).unwrap_or(false) {
                    Ok($name(text))
                } else {
                    Err(format!(
                        "{text:?} is no {}: it must match {}",
                        stringify!($name),
                        $pattern
                    ))
                }
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> String {
                value.0
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({
                    "description": concat!($($doc, "\n"),+).trim().replace("\n ", "\n"),
                    "type": "string",
                    "pattern": $pattern
                })
            }
        }
    };
}

/// A fact with two sides, each named here and written as the JSON boolean the
/// documents give it.
macro_rules! flag {
    (
        $(#[doc = $doc:literal])+ $name:ident,
        true: $(#[doc = $yes_doc:literal])+ $yes:ident,
        false: $(#[doc = $no_doc:literal])+ $no:ident
    ) => {
        $(#[doc = $doc])+
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(from = "bool", into = "bool")]
        pub enum $name {
            $(#[doc = $yes_doc])+
            $yes,
            $(#[doc = $no_doc])+
            $no,
        }

        impl From<bool> for $name {
            fn from(flag: bool) -> Self {
                if flag { $name::$yes } else { $name::$no }
            }
        }

        impl From<$name> for bool {
            fn from(flag: $name) -> bool {
                matches!(flag, $name::$yes)
            }
        }

        impl JsonSchema for $name {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(generator: &mut SchemaGenerator) -> Schema {
                bool::json_schema(generator)
            }
        }
    };
}

flag!(
    /// Whether a discovery plugin has more to give.
    Continuation,
    true: /// There is more to fetch.
    More,
    false: /// Everything there was has been fetched.
    Complete
);

flag!(
    /// Whether a prune was carried out.
    PruneMode,
    true: /// What it counts was removed.
    Applied,
    false: /// It was only counted.
    Counted
);

flag!(
    /// Whether a judge must give its reasoning.
    RationalePolicy,
    true: /// It must.
    Required,
    false: /// It need not.
    Optional
);

flag!(
    /// Whether every violation must name a file and a line.
    AttributionPolicy,
    true: /// Each must.
    Required,
    false: /// One may stand without.
    Optional
);

flag!(
    /// Whether a diff's text is kept.
    PatchRetention,
    true: /// `history-diff` gives it.
    Kept,
    false: /// Only the facts of the change are left.
    NotKept
);

patterned!(
    unordered:
    /// A moment, as RFC 3339 in UTC (`2026-07-04T15:30:00Z`).
    Timestamp,
    concat!(
        // A day its month has, 29 February only in a leap year.
        r"^(?:[0-9]{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12][0-9]|3[01])",
        r"|(?:0[469]|11)-(?:0[1-9]|[12][0-9]|30)|02-(?:0[1-9]|1[0-9]|2[0-8]))",
        r"|(?:[0-9]{2}(?:0[48]|[2468][048]|[13579][26])|(?:[02468][048]|[13579][26])00)-02-29)",
        r"T(?:[01][0-9]|2[0-3]):[0-5][0-9]:(?:[0-5][0-9]|60)(?:\.[0-9]+)?Z$"
    )
);

impl Timestamp {
    /// The moment as a text that sorts by time, one moment having one: `10Z` is
    /// `10.0Z` and comes before `10.5Z`, which the timestamps' own texts deny.
    pub(crate) fn sortable(&self) -> &str {
        let text = self.0.trim_end_matches('Z');
        match text.contains('.') {
            true => text.trim_end_matches('0').trim_end_matches('.'),
            false => text,
        }
    }
}

impl PartialEq for Timestamp {
    fn eq(&self, other: &Self) -> bool {
        self.sortable() == other.sortable()
    }
}

impl Eq for Timestamp {}

impl PartialOrd for Timestamp {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Timestamp {
    fn cmp(&self, other: &Self) -> Ordering {
        self.sortable().cmp(other.sortable())
    }
}

impl std::hash::Hash for Timestamp {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.sortable().hash(state);
    }
}

patterned!(
    /// A rule's id: the id of the source that declares it, `#`, and its name.
    /// One definition is one rule in every repository that uses it. Nothing
    /// stands before the `#` where the source was never recorded.
    RuleId,
    r"^[^\r\n]*#[A-Za-z][A-Za-z0-9_]*$"
);

patterned!(
    /// The llmlint command that ran, as typed (`lint`, `lint-config`). A later
    /// llmlint may record others, which is no change to this document's shape.
    CommandName,
    r"^[a-z]+(?:-[a-z]+)*$"
);

patterned!(
    /// The SHA-256, in lowercase hexadecimal, of what a judge is told of a rule:
    /// two evaluations with one digest judged the same wording.
    Digest,
    r"^[0-9a-f]{64}$"
);

patterned!(
    /// A commit's full id, as git writes it: 40 (SHA-1) or 64 (SHA-256)
    /// lowercase hexadecimal digits.
    CommitId,
    r"^(?:[0-9a-f]{40}|[0-9a-f]{64})$"
);

patterned!(
    /// The id of a file that declares rules: `host/owner/name/path` where the file
    /// lives in a hosted repository, whether it was read from a checkout or from a
    /// plugin address naming that repository; else the plugin address without its
    /// pin; else `local:` and the absolute path.
    SourceId,
    concat!(
        r"^(?:[^/:\s]+(?::[0-9]+)?(?:/[^/\r\n]+){3,}",
        r"|(?:https?|file)://[^\r\n]+",
        r"|local:(?:/|[A-Za-z]:[/\\]|\\\\)[^\r\n]*)$"
    )
);

patterned!(
    /// A hosted repository, as `host/owner/name`. An owner may itself be nested
    /// (`host/group/team/name`).
    RepositoryId,
    r"^[^/\s]+(?:/[^/\s]+){2,}$"
);

patterned!(
    /// The id of one llmlint run.
    RunId,
    r"^\S+$"
);

patterned!(
    /// The name a discovery plugin is registered under.
    DiscoveryName,
    r"^[^\r\n]+$"
);

patterned!(
    /// A web address a person can open.
    Url,
    r"^https?://\S+$"
);

patterned!(
    /// A file's path as it was recorded: never blank, and otherwise unchecked,
    /// since a file may have any name and a judge may misname one.
    FilePath,
    r"\S"
);

patterned!(
    /// A directory's absolute path, on whichever platform recorded it.
    Directory,
    r"^(?:/|[A-Za-z]:[/\\]|\\\\)"
);

patterned!(
    /// A label's key: 1 to 64 ASCII letters, digits, `.`, `_` or `-`, beginning
    /// with a letter or digit.
    LabelKey,
    r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$"
);

patterned!(
    /// A label's value: 1 to 256 characters, none of them a control character.
    LabelValue,
    r"^[^\x00-\x1f\x7f-\x9f]{1,256}$"
);

patterned!(
    /// What a file was read at: a commit, a branch or a tag.
    Revision,
    r"^\S+$"
);

patterned!(
    /// The version a rule set declares: 1 to 3 numbers (`2`, `2.1`, `2.1.0`).
    DeclaredVersion,
    r"^[0-9]+(?:\.[0-9]+){0,2}$"
);

patterned!(
    /// The version of a rule set a config asks for: the leading numbers of the ones
    /// it takes (the `1` of `…@1`).
    VersionPin,
    r"^[0-9]+(?:\.[0-9]+){0,2}$"
);

patterned!(
    /// A released tool's version (`0.5.0`).
    ToolVersion,
    r"^[0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?$"
);

patterned!(
    /// An environment variable's name.
    VariableName,
    r"^[^=\s\x00]+$"
);

patterned!(
    /// Where a page starts: given back as it came, and read by nothing else.
    PageCursor,
    r"\S"
);

patterned!(
    /// How far a discovery plugin has been read: its own word, given back as it
    /// came.
    DiscoveryCursor,
    r"\S"
);

patterned!(
    /// A harness's name, as oneharness spells it (`claude-code`).
    HarnessName,
    r"^\S+$"
);

patterned!(
    /// A model's name, as its harness spells it.
    ModelName,
    r"\S"
);

/// Why no judge was asked about a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SkipReason {
    /// No file it covers was in the run.
    NoFiles,
    /// Every file it covers is suppressed by an ignore directive.
    AllFilesIgnored,
    /// Its config says it is never relevant.
    NeverRelevant,
}

/// Where a row came from: `local`, this machine's own history, or the name of the
/// discovery plugin it came through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum DiscoveredBy {
    /// This machine's own history.
    Local,
    /// A discovery plugin.
    Plugin(DiscoveryName),
}

const LOCAL: &str = "local";

impl TryFrom<String> for DiscoveredBy {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        if text == LOCAL {
            Ok(DiscoveredBy::Local)
        } else {
            DiscoveryName::try_from(text).map(DiscoveredBy::Plugin)
        }
    }
}

impl From<DiscoveredBy> for String {
    fn from(origin: DiscoveredBy) -> String {
        match origin {
            DiscoveredBy::Local => LOCAL.to_string(),
            DiscoveredBy::Plugin(name) => name.into(),
        }
    }
}

impl JsonSchema for DiscoveredBy {
    fn schema_name() -> Cow<'static, str> {
        "DiscoveredBy".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Where a row came from: `local`, this machine's own history, or \
                            the name of the discovery plugin it came through.",
            "anyOf": [
                {"type": "string", "const": LOCAL},
                generator.subschema_for::<DiscoveryName>()
            ]
        })
    }
}

patterned!(
    /// The harness's own id of a session.
    SessionId,
    r"^\S+$"
);

patterned!(
    /// The project the harness's history files a session under.
    ProjectId,
    r"\S"
);

patterned!(
    /// The id of one record in the harness's history.
    HistoryRecordId,
    r"^\S+$"
);

patterned!(
    /// A pattern that selects files by path.
    Glob,
    r"\S"
);

patterned!(
    /// The name of a rule's field, as a config spells it (`judges`). A later
    /// llmlint may give a rule others, which is no change to this document's
    /// shape.
    FieldName,
    r"^[a-z]+(?:_[a-z]+)*$"
);

/// How a rule came out of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Judged, and it held.
    Pass,
    /// Judged, and it was violated.
    Fail,
    /// It does not apply to the change.
    NotRelevant,
    /// No file it covers was in the run.
    Skipped,
    /// Every file it covers is suppressed by an ignore directive.
    Ignored,
    /// No usable verdict came back.
    Errored,
}

/// How many times each outcome occurred.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Counts {
    pub pass: u64,
    pub fail: u64,
    pub not_relevant: u64,
    pub skipped: u64,
    pub ignored: u64,
    pub errored: u64,
}

/// One place a rule was violated, as the judge reported it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Violation {
    /// The file, relative to the run's directory.
    #[serde(deserialize_with = "written")]
    pub file: Option<FilePath>,
    /// The first line, counted from 1.
    #[serde(deserialize_with = "written")]
    pub line: Option<u64>,
    /// The last line, where the violation spans several.
    #[serde(deserialize_with = "written")]
    pub end_line: Option<u64>,
    /// What is wrong there.
    #[serde(deserialize_with = "written")]
    pub message: Option<String>,
}

/// What kind of file declares a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SourceKind {
    /// A shared rule set a config names under `plugins`.
    Plugin,
    /// A config file.
    File,
}

/// The file that declares a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Source {
    pub id: SourceId,
    pub kind: SourceKind,
    /// The hosted repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    /// The file's path: in its repository, else on its machine.
    #[serde(deserialize_with = "written")]
    pub path: Option<FilePath>,
    /// The commit, branch or tag the file was read at.
    #[serde(deserialize_with = "written")]
    pub r#ref: Option<Revision>,
    /// The version the file declares.
    #[serde(deserialize_with = "written")]
    pub version: Option<DeclaredVersion>,
    /// The version the config asked for (the `1` of `…@1`).
    #[serde(deserialize_with = "written")]
    pub pin: Option<VersionPin>,
    /// Where a person can read the file.
    #[serde(deserialize_with = "written")]
    pub url: Option<Url>,
}

/// One field of a rule that a config changed from what the rule's source says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleOverride {
    /// The field's name, as a config spells it.
    pub field: FieldName,
    /// The file that changed it.
    pub source: Source,
    /// Where in that file, counted from 1.
    #[serde(deserialize_with = "written")]
    pub line: Option<u64>,
    /// Where a person can read that line.
    #[serde(deserialize_with = "written")]
    pub url: Option<Url>,
}

/// The globs that say which files a rule covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleFiles {
    pub include: Vec<Glob>,
    /// Taken from what `include` selects.
    pub exclude: Vec<Glob>,
}

/// One rule, as the judge is given it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleDefinition {
    pub id: RuleId,
    /// The rule's name.
    #[schemars(with = "String")]
    pub name: RuleName,
    /// The invariant the judge evaluates.
    pub description: String,
    /// The name of the agent that judges it.
    #[schemars(with = "String")]
    pub agent: AgentName,
    /// How many independent judges vote on it.
    pub judges: u32,
    /// The files it covers.
    pub files: RuleFiles,
    /// `true` when it is always judged, `false` when never, else the condition
    /// the judge decides first.
    pub relevance: Relevance,
    /// Whether the judge must give its reasoning.
    pub rationale: RationalePolicy,
    /// Whether every violation must name a file and a line.
    pub require_line_attribution: AttributionPolicy,
    /// The file that declares it.
    pub source: Source,
    /// Where in that file, counted from 1.
    #[serde(deserialize_with = "written")]
    pub line: Option<u64>,
    /// Where a person can read that line.
    #[serde(deserialize_with = "written")]
    pub url: Option<Url>,
    /// The fields other configs changed, in the order they were applied.
    pub overrides: Vec<RuleOverride>,
    pub digest: Digest,
}

/// An agent that judges rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Agent {
    /// The agent's name, `default` for the one a rule naming none gets.
    #[schemars(with = "String")]
    pub name: AgentName,
    /// The reviewer context its prompt gives it, empty when it sets none.
    pub framing: String,
}

/// The rules one repository is judged by, complete on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleSet {
    pub schema_version: SchemaVersion,
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    /// Every file that declares or overrides one of the rules.
    pub sources: Vec<Source>,
    pub agents: Vec<Agent>,
    /// The rules, in config order.
    pub rules: Vec<RuleDefinition>,
}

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

/// One file of a judged diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiffFile {
    pub path: FilePath,
    /// Lines added; `null` where lines are not counted (a binary file).
    #[serde(deserialize_with = "written")]
    pub added: Option<u64>,
    /// Lines removed; `null` where lines are not counted (a binary file).
    #[serde(deserialize_with = "written")]
    pub removed: Option<u64>,
}

/// The change a run judged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiffFacts {
    /// The commit the change is taken from.
    #[serde(deserialize_with = "written")]
    pub base: Option<CommitId>,
    /// The commit judged; `null` when the working tree was.
    #[serde(deserialize_with = "written")]
    pub head: Option<CommitId>,
    #[serde(deserialize_with = "written")]
    pub base_url: Option<Url>,
    #[serde(deserialize_with = "written")]
    pub head_url: Option<Url>,
    /// Where a person can read the change.
    #[serde(deserialize_with = "written")]
    pub compare_url: Option<Url>,
    pub files: Vec<DiffFile>,
    /// Whether the diff's text is kept (`history-diff` gives it).
    pub patch: PatchRetention,
}

/// How much of a run was recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Recorded {
    /// Everything these documents hold.
    Full,
    /// Its outcomes alone: an older llmlint recorded it.
    OutcomesOnly,
}

/// One run of llmlint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RunRow {
    pub id: RunId,
    pub timestamp: Timestamp,
    pub command: CommandName,
    #[serde(deserialize_with = "written")]
    pub llmlint_version: Option<ToolVersion>,
    #[serde(deserialize_with = "written")]
    pub exit_code: Option<i32>,
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    /// The directory it ran in.
    #[serde(deserialize_with = "written")]
    pub directory: Option<Directory>,
    pub counts: Counts,
    /// The change it judged; `null` when it judged whole files, or when that was
    /// never recorded (`recorded` tells the two apart).
    #[serde(deserialize_with = "written")]
    pub diff: Option<DiffFacts>,
    /// The labels the caller gave the run.
    pub labels: BTreeMap<LabelKey, LabelValue>,
    /// The labels the harness's own history holds for it.
    pub harness_labels: BTreeMap<LabelKey, LabelValue>,
    pub recorded: Recorded,
    /// The discovery plugin it came through, `local` being this machine's own
    /// history. llmlint writes the registered name over whatever a
    /// `discovery-answer` gives.
    pub discovered_by: DiscoveredBy,
}

/// Whether the harness kept a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ConversationState {
    Recorded,
    NotRecorded,
}

/// One session a judge held with a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Conversation {
    /// The rules judged in it.
    pub rules: Vec<RuleId>,
    #[serde(deserialize_with = "written")]
    pub harness: Option<HarnessName>,
    #[serde(deserialize_with = "written")]
    pub model: Option<ModelName>,
    /// The harness's session id.
    #[serde(deserialize_with = "written")]
    pub session: Option<SessionId>,
    /// The project the harness's history files it under.
    #[serde(deserialize_with = "written")]
    pub project: Option<ProjectId>,
    /// The directory of that history.
    #[serde(deserialize_with = "written")]
    pub history_dir: Option<Directory>,
    /// The records that history holds for it.
    pub history_ids: Vec<HistoryRecordId>,
    pub state: ConversationState,
}

/// How the judges voted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Votes {
    /// How many voted.
    pub total: u32,
    /// How many found that the rule held.
    pub hold: u32,
}

/// What one judge found, in the words `Outcome` has for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JudgeOutcome {
    /// The rule applies, and it held.
    Pass,
    /// The rule applies, and it was violated.
    Fail,
    /// The rule does not apply to the change.
    NotRelevant,
}

/// One judge's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Judge {
    pub outcome: JudgeOutcome,
    #[serde(deserialize_with = "written")]
    pub rationale: Option<String>,
    /// What this judge reported, empty where only the rule's own were kept.
    pub violations: Vec<Violation>,
}

/// How one rule came out of one run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleOutcome {
    pub rule_id: RuleId,
    pub outcome: Outcome,
    #[serde(deserialize_with = "written")]
    pub rationale: Option<String>,
    /// `null` when no judge was asked.
    #[serde(deserialize_with = "written")]
    pub votes: Option<Votes>,
    /// Each judge's answer, empty where only the vote was kept.
    pub judges: Vec<Judge>,
    pub violations: Vec<Violation>,
    /// Why no judge was asked.
    #[serde(deserialize_with = "written")]
    pub skip_reason: Option<SkipReason>,
    /// Where it was judged: indexes, from 0, into the run's `conversations`.
    pub conversations: Vec<u32>,
}

/// What a set of repositories adds up to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Totals {
    pub runs: u64,
    /// Distinct rules evaluated.
    pub rules: u64,
    /// Rules whose latest evaluation failed.
    pub failing_rules: u64,
}

/// One repository llmlint has run in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RepositoryOverview {
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    /// The directory of its latest run.
    #[serde(deserialize_with = "written")]
    pub directory: Option<Directory>,
    #[serde(flatten)]
    pub totals: Totals,
    /// When its latest run was.
    #[serde(deserialize_with = "written")]
    pub last_run: Option<Timestamp>,
}

/// Every repository llmlint has run in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryOverview {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
    pub repositories: Vec<RepositoryOverview>,
    pub totals: Totals,
}

/// A page of runs, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryList {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
    pub rows: Vec<RunRow>,
    /// Asks for the next page; `null` on the last.
    #[serde(deserialize_with = "written")]
    pub next_cursor: Option<PageCursor>,
    /// How many rows every page holds together.
    pub total: u64,
}

/// One run, with everything recorded about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryRun {
    pub schema_version: SchemaVersion,
    #[serde(flatten)]
    pub row: RunRow,
    /// The rules it ran with.
    #[serde(deserialize_with = "written")]
    pub rule_set: Option<RuleSet>,
    pub outcomes: Vec<RuleOutcome>,
    /// What kept judges from answering.
    pub errors: Vec<String>,
    pub conversations: Vec<Conversation>,
}

impl RuleId {
    /// The id of the source that declares it, empty where that was never recorded.
    pub fn source(&self) -> &str {
        self.0.rsplit_once('#').map_or("", |(source, _)| source)
    }

    /// The rule's name.
    pub fn name(&self) -> &str {
        self.0.rsplit_once('#').map_or("", |(_, name)| name)
    }
}

impl HistoryRun {
    /// Set its `counts` from its `outcomes`.
    pub(crate) fn count_outcomes(&mut self) {
        self.row.counts = Counts::default();
        for outcome in &self.outcomes {
            super::origin::count(&mut self.row.counts, outcome.outcome);
        }
    }
}

/// Why something a run points to cannot be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Unavailable {
    /// It was never recorded.
    NotRecorded,
    /// It was recorded, and is gone.
    Missing,
    /// It is there, and cannot be read.
    Unreadable,
    /// The discovery plugin that holds it did not answer.
    Unreachable,
}

/// The change one run judged, with its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryDiff {
    pub schema_version: SchemaVersion,
    /// The run's id.
    pub run: RunId,
    /// The change; `null` when the run judged no diff.
    #[serde(deserialize_with = "written")]
    pub diff: Option<DiffFacts>,
    /// The diff's text.
    #[serde(deserialize_with = "written")]
    pub patch: Option<String>,
    /// Why there is no `patch`: `not-recorded` when there was a diff and its text
    /// was not kept. `null` when there is a `patch`, and when the run judged no
    /// diff at all, since then nothing is missing.
    #[serde(deserialize_with = "written")]
    pub unavailable: Option<Unavailable>,
}

/// One conversation of one run, with its transcript.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryConversation {
    pub schema_version: SchemaVersion,
    /// The run's id.
    pub run: RunId,
    /// Which of the run's `conversations`, from 0.
    pub index: u32,
    pub conversation: Conversation,
    /// The session's records in file order, exactly as `oneharness history show
    /// --format json` prints them.
    #[serde(deserialize_with = "written")]
    pub records: Option<Vec<Value>>,
    /// Why there are no `records`; `null` when there are.
    #[serde(deserialize_with = "written")]
    pub unavailable: Option<Unavailable>,
}

/// A source and what its rules add up to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SourceCounts {
    pub source: Source,
    /// How many of its rules were evaluated.
    pub rules: u64,
    /// Every evaluation of them.
    pub counts: Counts,
}

/// One evaluation of a rule, briefly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecentEvaluation {
    /// The run's id.
    pub run: RunId,
    pub timestamp: Timestamp,
    pub outcome: Outcome,
}

/// One rule and how it has fared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleRow {
    pub definition: RuleDefinition,
    /// The repositories it was evaluated in.
    pub repositories: Vec<RepositoryId>,
    pub counts: Counts,
    #[serde(deserialize_with = "written")]
    pub last_evaluated: Option<Timestamp>,
    #[serde(deserialize_with = "written")]
    pub last_failed: Option<Timestamp>,
    /// Its newest 20 evaluations, oldest first.
    pub recent: Vec<RecentEvaluation>,
}

/// A page of rules, with how each has fared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryRules {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
    pub sources: Vec<SourceCounts>,
    pub rows: Vec<RuleRow>,
    /// Asks for the next page; `null` on the last.
    #[serde(deserialize_with = "written")]
    pub next_cursor: Option<PageCursor>,
    /// How many rows every page holds together.
    pub total: u64,
}

/// One wording a rule has had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleVersion {
    pub digest: Digest,
    pub description: String,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
}

/// One evaluation of a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Evaluation {
    /// The run's id.
    pub run: RunId,
    pub timestamp: Timestamp,
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    /// The change judged.
    #[serde(deserialize_with = "written")]
    pub diff: Option<DiffFacts>,
    pub outcome: Outcome,
    #[serde(deserialize_with = "written")]
    pub rationale: Option<String>,
    pub violations: Vec<Violation>,
    /// Which wording was judged.
    #[serde(deserialize_with = "written")]
    pub definition_digest: Option<Digest>,
}

/// One rule's history: a page of its evaluations, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryRule {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
    /// The rule as last seen.
    pub definition: RuleDefinition,
    /// Its wordings, newest first.
    pub versions: Vec<RuleVersion>,
    pub counts: Counts,
    pub evaluations: Vec<Evaluation>,
    /// Asks for the next page of `evaluations`; `null` on the last.
    #[serde(deserialize_with = "written")]
    pub next_cursor: Option<PageCursor>,
    /// How many `evaluations` every page holds together.
    pub total: u64,
}

/// The disk one repository's history takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RepositoryUsage {
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    pub runs: u64,
    pub bytes: u64,
}

/// The disk what is indexed from one discovery plugin takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredUsage {
    /// The discovery plugin's name.
    pub name: DiscoveryName,
    pub bytes: u64,
}

/// The disk history takes: this machine's own, and apart from it what is indexed
/// from each discovery plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryUsage {
    pub schema_version: SchemaVersion,
    /// The history directory.
    pub directory: Directory,
    pub bytes: u64,
    pub runs: u64,
    /// The part of `bytes` that kept diffs take.
    pub diff_bytes: u64,
    /// When the oldest run was; `null` when there is none.
    #[serde(deserialize_with = "written")]
    pub oldest: Option<Timestamp>,
    /// When the newest run was; `null` when there is none.
    #[serde(deserialize_with = "written")]
    pub newest: Option<Timestamp>,
    pub repositories: Vec<RepositoryUsage>,
    pub discovered: Vec<DiscoveredUsage>,
}

/// What a prune removes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryPrune {
    pub schema_version: SchemaVersion,
    pub runs: u64,
    pub bytes: u64,
    /// Whether it was removed, rather than only counted.
    pub applied: PruneMode,
}

/// Where each discovery plugin stands after being asked for what is new.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryRefresh {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
}

/// What part of a run to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ReadPart {
    /// Its diff: the answer holds a `history-diff`.
    Diff,
    /// One conversation: the answer holds a `history-conversation`.
    Conversation,
}

/// What llmlint writes to a discovery plugin, as one JSON document on its
/// standard input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "request", rename_all = "kebab-case")]
pub enum DiscoveryRequest {
    /// Asks for the runs recorded since `cursor`.
    Discover {
        schema_version: SchemaVersion,
        /// The `cursor` the plugin last answered with; `null` the first time.
        #[serde(deserialize_with = "written")]
        cursor: Option<DiscoveryCursor>,
    },
    /// Asks for the text behind one run it gave.
    Read {
        schema_version: SchemaVersion,
        /// The run's id.
        run: RunId,
        what: ReadPart,
        /// Which of the run's `conversations`, from 0; `null` for a `diff`.
        #[serde(deserialize_with = "written")]
        index: Option<u32>,
    },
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

/// What a discovery plugin found: its answer to `discover`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Discovered {
    pub schema_version: SchemaVersion,
    /// Runs recorded since the request's `cursor`.
    pub runs: Vec<HistoryRun>,
    /// The rules repositories are judged by, runs or none.
    pub rule_sets: Vec<RuleSet>,
    /// What the next `discover` should carry to get only what is newer.
    #[serde(deserialize_with = "written")]
    pub cursor: Option<DiscoveryCursor>,
    /// Whether there is already more to ask for.
    pub more: Continuation,
}

/// The answer to a `read` of a `diff`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReadDiff {
    pub schema_version: SchemaVersion,
    pub diff: HistoryDiff,
}

/// The answer to a `read` of a `conversation`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReadConversation {
    pub schema_version: SchemaVersion,
    pub conversation: HistoryConversation,
}

/// The answer to any request a discovery plugin cannot serve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveryRefusal {
    pub schema_version: SchemaVersion,
    pub error: DiscoveryError,
}

/// What a discovery plugin writes back, as one JSON document on its standard
/// output. Which answer it is shows in its members: `error` is read first, then
/// `diff`, then `conversation`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum DiscoveryAnswer {
    Error(DiscoveryRefusal),
    Diff(Box<ReadDiff>),
    Conversation(Box<ReadConversation>),
    Discovered(Discovered),
}

// By member rather than `untagged`, whose only error is that no variant matched:
// a plugin's author needs to be told which member is wrong.
impl<'de> Deserialize<'de> for DiscoveryAnswer {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let answer = Value::deserialize(deserializer)?;
        let holds = |member: &str| answer.get(member).is_some();
        if holds("error") {
            serde_json::from_value(answer).map(DiscoveryAnswer::Error)
        } else if holds("diff") {
            serde_json::from_value(answer).map(DiscoveryAnswer::Diff)
        } else if holds("conversation") {
            serde_json::from_value(answer).map(DiscoveryAnswer::Conversation)
        } else {
            serde_json::from_value(answer).map(DiscoveryAnswer::Discovered)
        }
        .map_err(de::Error::custom)
    }
}

/// Every document: its type, its name on the command line and in the bundle, and
/// nothing else, so none can be declared without a schema.
macro_rules! documents {
    ($($(#[doc = $doc:literal])+ $type:ident = $name:literal,)+) => {
        /// A document's name.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
        pub enum DocumentName {
            $($(#[doc = $doc])+ #[value(name = $name)] $type,)+
        }

        impl DocumentName {
            /// Every document, in the order they are declared.
            pub const ALL: &'static [DocumentName] = &[$(DocumentName::$type,)+];

            /// The name itself.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(DocumentName::$type => $name,)+
                }
            }

            fn root_schema(self) -> Schema {
                match self {
                    $(DocumentName::$type => generator().into_root_schema_for::<$type>(),)+
                }
            }

            fn define(self, generator: &mut SchemaGenerator) -> Schema {
                match self {
                    $(DocumentName::$type => generator.subschema_for::<$type>(),)+
                }
            }

            #[cfg(test)]
            fn round_trip(self, document: &Value) -> serde_json::Result<Value> {
                match self {
                    $(DocumentName::$type => {
                        serde_json::to_value(serde_json::from_value::<$type>(document.clone())?)
                    })+
                }
            }
        }
    };
}

documents! {
    /// The rules one repository is judged by.
    RuleSet = "rule-set",
    /// Every repository llmlint has run in.
    HistoryOverview = "history-overview",
    /// A page of runs.
    HistoryList = "history-list",
    /// One run, with everything recorded about it.
    HistoryRun = "history-run",
    /// The change one run judged.
    HistoryDiff = "history-diff",
    /// One conversation of one run.
    HistoryConversation = "history-conversation",
    /// A page of rules, with how each has fared.
    HistoryRules = "history-rules",
    /// One rule's history.
    HistoryRule = "history-rule",
    /// The disk history takes.
    HistoryUsage = "history-usage",
    /// What a prune removes.
    HistoryPrune = "history-prune",
    /// Where each discovery plugin stands after a refresh.
    HistoryRefresh = "history-refresh",
    /// What llmlint writes to a discovery plugin.
    DiscoveryRequest = "discovery-request",
    /// What a discovery plugin writes back.
    DiscoveryAnswer = "discovery-answer",
}

// The schema of what is written, not of what is accepted: only there is a
// nullable member required.
fn generator() -> SchemaGenerator {
    SchemaSettings::draft2020_12()
        .for_serialize()
        .into_generator()
}

/// One document's JSON Schema (2020-12).
pub fn schema(name: DocumentName) -> Value {
    name.root_schema().to_value()
}

/// Every document in one JSON Schema: `properties` maps each document's name to
/// its type, and `$defs` holds every type once.
pub fn bundle() -> Value {
    let mut generator = generator();
    let properties: serde_json::Map<String, Value> = DocumentName::ALL
        .iter()
        .map(|name| {
            let schema = name.define(&mut generator);
            (name.as_str().to_string(), schema.to_value())
        })
        .collect();
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "Documents",
        "description": "Every llmlint document, by name.",
        "type": "object",
        "properties": properties,
        "required": DocumentName::ALL.iter().map(|n| n.as_str()).collect::<Vec<_>>(),
        "$defs": generator.take_definitions(true),
    })
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::domain::labels::parse_entry;

    const SCHEMAS: &str = "tests/fixtures/document_schemas";
    const EXAMPLES: &str = "tests/fixtures/history_documents";

    fn at(directory: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(directory)
    }

    /// Every example, as (its file's stem, its document, its JSON). The stem up
    /// to the first dot is the document's name.
    fn examples() -> Vec<(String, DocumentName, Value)> {
        let mut examples: Vec<_> = std::fs::read_dir(at(EXAMPLES))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|e| e == "json"))
            .map(|path| {
                let stem = path.file_stem().unwrap().to_str().unwrap().to_string();
                let document = stem.split('.').next().unwrap();
                let name = *DocumentName::ALL
                    .iter()
                    .find(|name| name.as_str() == document)
                    .unwrap_or_else(|| panic!("{stem}: no document {document:?}"));
                let text = std::fs::read_to_string(&path).unwrap();
                (stem, name, serde_json::from_str(&text).unwrap())
            })
            .collect();
        examples.sort_by(|a, b| a.0.cmp(&b.0));
        examples
    }

    fn example(stem: &str) -> Value {
        let (_, _, document) = examples().into_iter().find(|e| e.0 == stem).unwrap();
        document
    }

    #[test]
    fn a_timestamp_is_a_day_the_calendar_has() {
        let is_one = |text: &str| Timestamp::try_from(text.to_string()).is_ok();
        for day in ["2026-07-31", "2026-02-28", "2024-02-29", "2000-02-29"] {
            assert!(is_one(&format!("{day}T23:59:60.5Z")), "{day}");
        }
        for day in [
            "2026-02-29",
            "1900-02-29",
            "2026-04-31",
            "2026-13-01",
            "2026-01-00",
        ] {
            assert!(!is_one(&format!("{day}T00:00:00Z")), "{day}");
        }
        for moment in [
            "2026-07-04T24:00:00Z",
            "2026-07-04T15:30:00+01:00",
            "2026-07-04",
        ] {
            assert!(!is_one(moment), "{moment}");
        }
    }

    #[test]
    fn timestamps_compare_by_time() {
        let at = |text: &str| Timestamp::try_from(format!("2026-07-05T14:{text}Z")).unwrap();
        let ordered = ["22:09.9", "22:10", "22:10.05", "22:10.5", "22:11", "23:00"];
        assert!(ordered.windows(2).all(|two| at(two[0]) < at(two[1])));
        assert_eq!(at("22:10"), at("22:10.00"));
        assert_eq!(at("22:10.5"), at("22:10.50"));
    }

    /// A change is named by full commit ids: a branch or a shortened id would name
    /// another commit later.
    #[test]
    fn a_change_is_between_full_commit_ids() {
        let (_, name, document) = examples()
            .into_iter()
            .find(|e| e.0 == "history-run.errored")
            .unwrap();
        for at in ["/diff/base", "/diff/head"] {
            for no_id in ["main", "86436258", ""] {
                let mut altered = document.clone();
                *altered.pointer_mut(at).unwrap() = json!(no_id);
                assert!(name.round_trip(&altered).is_err(), "{at} {no_id:?}");
                assert!(
                    !jsonschema::is_valid(&schema(name), &altered),
                    "the schema takes {at} {no_id:?}"
                );
            }
        }
    }

    /// The type and its schema take what an identity is, and refuse what it is not.
    #[test]
    fn an_identity_is_held_to_its_form() {
        fn check<T: JsonSchema + de::DeserializeOwned>(good: &[&str], bad: &[&str]) {
            let schema = generator().into_root_schema_for::<T>().to_value();
            for (texts, is_one) in [(good, true), (bad, false)] {
                for text in texts {
                    let read = serde_json::from_value::<T>(json!(text)).is_ok();
                    let valid = jsonschema::is_valid(&schema, &json!(text));
                    assert_eq!(
                        (read, valid),
                        (is_one, is_one),
                        "{} {text:?}",
                        T::schema_name()
                    );
                }
            }
        }
        check::<SourceId>(
            &[
                "github.example.com/acme/shared-rules/rules/shared.yml",
                "https://rules.example.com/shared.yml",
                "file:///srv/example/shared.yml",
                "local:/srv/example/my rules/llmlint.yml",
                r"local:C:\example\llmlint.yml",
            ],
            &[
                "",
                "llmlint.yml",
                "github.example.com/acme/shared-rules",
                "local:llmlint.yml",
            ],
        );
        check::<RepositoryId>(
            &[
                "github.example.com/acme/billing",
                "git.example.com/a/b/billing",
            ],
            &[
                "",
                "billing",
                "acme/billing",
                "https://github.example.com/acme/billing",
            ],
        );
        check::<Url>(
            &["https://github.example.com/acme/billing#L5"],
            &["", "github.example.com/acme", "javascript:alert(1)"],
        );
        check::<Directory>(
            &["/srv/example", r"C:\example", r"\\host\share"],
            &["", "example", "./example", "C:example"],
        );
        check::<DeclaredVersion>(&["2", "2.1.0"], &["", "v2", "2.", "1.2.3.4"]);
        check::<ToolVersion>(&["0.5.0", "1.0.0-rc.1"], &["", "0.5", "latest"]);
        check::<VariableName>(&["ARCHIVE_TOKEN"], &["", "A=b"]);
        check::<RunId>(&["20260705T142210Z-3a4b5"], &["", "two words"]);
        check::<DiscoveredBy>(&["local", "build-server"], &["", "two\nlines"]);
    }

    /// A label in a document is one `--label` takes, and no other.
    #[test]
    fn a_label_is_held_to_the_grammar_of_the_command_line() {
        let long = |n: usize| "a".repeat(n);
        for (key, value) in [
            ("branch".to_string(), "raise the limit".to_string()),
            ("9.a_b-c".into(), "\u{e9}=\u{1f600}".into()),
            (long(64), long(256)),
            (long(65), "v".into()),
            ("k".into(), long(257)),
            ("k".into(), String::new()),
            ("k".into(), "two\nlines".into()),
            ("k".into(), "\u{85}".into()),
            ("-k".into(), "v".into()),
            ("two words".into(), "v".into()),
        ] {
            let taken = parse_entry(&format!("{key}={value}"), "--label").is_ok();
            let (name, mut document) = (DocumentName::HistoryRun, example("history-run"));
            document["labels"] = json!({ key.as_str(): value });
            assert_eq!(
                name.round_trip(&document).is_ok(),
                taken,
                "{key:?}={value:?}"
            );
            assert_eq!(
                jsonschema::is_valid(&schema(name), &document),
                taken,
                "the schema on {key:?}={value:?}"
            );
        }
    }

    #[test]
    fn committed_schemas_match_the_types() {
        let mut schemas = vec![("bundle", bundle())];
        schemas.extend(DocumentName::ALL.iter().map(|n| (n.as_str(), schema(*n))));
        for (name, schema) in schemas {
            let path = at(SCHEMAS).join(format!("{name}.json"));
            let generated = format!("{}\n", serde_json::to_string_pretty(&schema).unwrap());
            if std::env::var_os("LLMLINT_UPDATE_SCHEMA").is_some() {
                std::fs::write(&path, &generated).unwrap();
            }
            assert!(
                std::fs::read_to_string(&path).unwrap_or_default() == generated,
                "{} is stale; regenerate with LLMLINT_UPDATE_SCHEMA=1",
                path.display()
            );
        }
    }

    #[test]
    fn every_document_has_an_example_that_its_schema_and_its_type_both_take_whole() {
        let examples = examples();
        for name in DocumentName::ALL {
            assert!(
                examples.iter().any(|e| e.1 == *name),
                "{} has no example",
                name.as_str()
            );
        }
        for (stem, name, document) in &examples {
            if let Err(error) = jsonschema::validate(&schema(*name), document) {
                panic!("{stem}: {error} at {}", error.instance_path());
            }
            let read = name
                .round_trip(document)
                .unwrap_or_else(|e| panic!("{stem}: {e}"));
            assert_eq!(&read, document, "{stem}");
        }
    }

    /// The paths of every object member and list item in `value`.
    fn pointers(value: &Value, at: String, out: &mut Vec<String>) {
        let children: Vec<(String, &Value)> = match value {
            Value::Object(members) => members.iter().map(|(k, v)| (k.clone(), v)).collect(),
            Value::Array(items) => items
                .iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v))
                .collect(),
            _ => return,
        };
        for (key, child) in children {
            let path = format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
            out.push(path.clone());
            pointers(child, path, out);
        }
    }

    /// What a program written against the schema sends is what is read: with any
    /// one member of any example gone, or any one value replaced by one no
    /// document uses, the schema and the type agree on whether it still stands.
    #[test]
    fn the_schema_and_the_type_refuse_the_same_documents() {
        for (stem, name, document) in examples() {
            let schema = schema(name);
            let validator = jsonschema::validator_for(&schema).unwrap();
            let agree = |altered: &Value, how: String| {
                assert_eq!(
                    validator.is_valid(altered),
                    name.round_trip(altered).is_ok(),
                    "{stem}: {how}"
                );
            };
            let mut paths = Vec::new();
            pointers(&document, String::new(), &mut paths);
            for path in paths {
                let mut altered = document.clone();
                *altered.pointer_mut(&path).unwrap() = json!("no such word");
                agree(&altered, format!("{path} replaced"));

                let (parent, key) = path.rsplit_once('/').unwrap();
                let mut altered = document.clone();
                let key = key.replace("~1", "/").replace("~0", "~");
                if let Some(Value::Object(members)) = altered.pointer_mut(parent) {
                    members.shift_remove(&key);
                    agree(&altered, format!("{path} removed"));
                }
            }
        }
    }

    #[test]
    fn a_member_nobody_declared_is_ignored() {
        for (stem, name, document) in examples() {
            let mut grown = document.clone();
            grown["a_later_member"] = json!({"any": 1});
            assert!(
                jsonschema::is_valid(&schema(name), &grown),
                "{stem}: the schema refuses an unknown member"
            );
            assert_eq!(name.round_trip(&grown).unwrap(), document, "{stem}");
        }
    }

    #[test]
    fn a_refused_document_says_why() {
        let refused = |name: DocumentName, document: Value| {
            name.round_trip(&document).unwrap_err().to_string()
        };
        let mut later = example("history-prune");
        later["schema_version"] = json!(2);
        assert!(refused(DocumentName::HistoryPrune, later).contains("schema_version is 2"));

        let mut answer = example("discovery-answer");
        answer["runs"][0]["timestamp"] = json!("yesterday");
        assert!(refused(DocumentName::DiscoveryAnswer, answer).contains("\"yesterday\""));

        let empty = json!({"schema_version": 1});
        assert!(refused(DocumentName::DiscoveryAnswer, empty).contains("`runs`"));
    }
}
