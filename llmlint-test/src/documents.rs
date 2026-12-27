//! The documents llmlint-test's suite runs, cases and examples are written in:
//! the one declaration of each, whose JSON Schema `llmlint-test schema` prints,
//! the goldens under `schemas/documents/` pin (regenerate with
//! `LLMLINT_UPDATE_SCHEMA=1 cargo test --manifest-path llmlint-test/Cargo.toml
//! -p llmlint-test --lib documents`), and `sdks/typescript` generates its types
//! from.
//!
//! What holds for all of them:
//!
//! - One JSON object, with [`SchemaVersion`] as `schema_version`.
//! - A fact that was never recorded is `null`, and its key is still written: a
//!   missing key is refused, never read as `null`.
//! - A reader ignores members it does not know. A new member is optional, with
//!   its default stated (`#[serde(default, skip_serializing_if = …)]` keeps it
//!   out of the schema's `required`); any other change raises `schema_version`.
//! - A whole llmlint document held here ([`LlmlintRun`] and its like) is carried
//!   as llmlint wrote it: the schema names the `llmlint schema` that describes
//!   it and copies nothing. The small shapes both tools use ([`Source`],
//!   [`SourceId`], [`Discovery`], [`Counts`], …) are declared again, and the gate
//!   holds each, pattern and all, equal to what the built `llmlint schema` prints
//!   (`every_shape_declared_in_both_tools_is_the_one_the_built_llmlint_prints`, in
//!   `tests/e2e/journeys/schema.rs`).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use schemars::generate::SchemaSettings;
use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Map, Value};

use crate::cases::Verdict;
use crate::names::{CaseName, CommitId, ExpectationText, PullRequest, RepoFile, RuleName};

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
pub(crate) fn written<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(deserializer)
}

/// A string held to one pattern, which is both its check and its JSON Schema.
/// Patterns keep to what `regex` and ECMA-262 read alike.
macro_rules! patterned {
    ($(#[doc = $doc:literal])+ $name:ident, $pattern:expr) => {
        $(#[doc = $doc])+
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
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

            fn try_from(text: String) -> std::result::Result<Self, String> {
                static PATTERN: std::sync::LazyLock<regex::Regex> =
                    std::sync::LazyLock::new(|| {
                        regex::Regex::new($pattern).expect("the pattern is a constant")
                    });
                if PATTERN.is_match(&text) {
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

        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "description": concat!($($doc, "\n"),+).trim().replace("\n ", "\n"),
                    "type": "string",
                    "pattern": $pattern
                })
            }
        }
    };
}
pub(crate) use patterned;

/// A fact with two sides, each named here and written as the JSON boolean the
/// documents give it.
macro_rules! flag {
    (
        $(#[doc = $doc:literal])+ $name:ident,
        true: $(#[doc = $yes_doc:literal])+ $yes:ident,
        false: $(#[doc = $no_doc:literal])+ $no:ident
    ) => {
        $(#[doc = $doc])+
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

        impl schemars::JsonSchema for $name {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                <bool as schemars::JsonSchema>::json_schema(generator)
            }
        }
    };
}
pub(crate) use flag;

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
    /// Whether a case answered as expected.
    CaseResult,
    true: /// Every expectation held.
    AsExpected,
    false: /// One did not hold, or was never decided.
    NotAsExpected
);

flag!(
    /// Whether an expectation held.
    ExpectationResult,
    true: /// It held.
    Met,
    false: /// It did not.
    Unmet
);

flag!(
    /// Whether a rule should apply to a change.
    Applicability,
    true: /// It should.
    Relevant,
    false: /// It should not.
    NotRelevant
);

patterned!(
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
    /// The text by which moments sort: `Z` sorts after a fraction's point.
    pub(crate) fn sortable(&self) -> &str {
        self.0.strip_suffix('Z').unwrap_or(&self.0)
    }
}

patterned!(
    /// A rule's id: the id of the source that declares it, `#`, and its name.
    /// One definition is one rule in every repository that uses it. Nothing
    /// stands before the `#` where the source was never recorded.
    RuleId,
    r"^[^\r\n]*#[A-Za-z][A-Za-z0-9_]*$"
);

impl RuleId {
    /// The rule's name.
    pub fn name(&self) -> &str {
        self.0.rsplit_once('#').map_or("", |(_, name)| name)
    }
}

patterned!(
    /// The SHA-256, in lowercase hexadecimal, of what a judge is told of a rule:
    /// two evaluations with one digest judged the same wording.
    Digest,
    r"^[0-9a-f]{64}$"
);

patterned!(
    /// llmlint-test's own word for how a case ended (`passed`, `errored`): shown,
    /// never interpreted. A later llmlint-test may use others, which is no change
    /// to this document's shape.
    CaseStatus,
    r"^[a-z]+(?:-[a-z]+)*$"
);

patterned!(
    /// The id of a file that declares rules: `host/owner/name/path` where the file
    /// lives in a hosted repository, whether it was read from a checkout or from a
    /// plugin address naming that repository; else the plugin address without its
    /// pin; else `local:` and the absolute path. A file on the machine a discovery
    /// plugin reads has the name that plugin is registered under in place of `local`.
    SourceId,
    concat!(
        r"^(?:[^/:\s]+(?::[0-9]+)?(?:/[^/\r\n]+){3,}",
        r"|(?:https?|file)://[^\r\n]+",
        r"|[a-z0-9-]+:(?:/|[A-Za-z]:[/\\]|\\\\)[^\r\n]*)$"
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

/// Where a row came from: `local`, this machine's own history, or the name of the
/// discovery plugin it came through.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
    /// The id of one suite run.
    SuiteId,
    r"^\S+$"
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

/// One wording a rule has had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleVersion {
    pub digest: Digest,
    pub description: String,
    pub first_seen: Timestamp,
    pub last_seen: Timestamp,
}

/// Whether the harness kept a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ConversationState {
    Recorded,
    NotRecorded,
}

/// Why llmlint cannot give a diff or a transcript, as its documents say it.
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

/// The disk what is indexed from one discovery plugin takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredUsage {
    /// The discovery plugin's name.
    pub name: DiscoveryName,
    pub bytes: u64,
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

/// The extension keyword that names, in a schema here, the `llmlint schema` that
/// describes the object it stands on.
pub const LLMLINT_SCHEMA_KEYWORD: &str = "x-llmlint-schema";

macro_rules! llmlint_document {
    ($name:ident, $document:literal) => {
        #[doc = concat!("llmlint's own `", $document, "` document, as llmlint wrote it.")]
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Map<String, Value>);

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({
                    "description": concat!(
                        "llmlint's own `", $document, "` document, as llmlint wrote it; `llmlint schema ",
                        $document, "` describes it."
                    ),
                    "type": "object",
                    "additionalProperties": true,
                    LLMLINT_SCHEMA_KEYWORD: $document
                })
            }
        }
    };
}

llmlint_document!(LlmlintRun, "history-run");
llmlint_document!(LlmlintDiff, "history-diff");
llmlint_document!(LlmlintConversation, "history-conversation");

/// A rule, as a test names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleRef {
    /// The rule's id, which joins its tests to its history; `null` for a rule no
    /// config declares.
    #[serde(deserialize_with = "written")]
    pub id: Option<RuleId>,
    pub name: RuleName,
    /// The file that declares it.
    #[serde(deserialize_with = "written")]
    pub source: Option<Source>,
    /// Where a person can read it.
    #[serde(deserialize_with = "written")]
    pub url: Option<Url>,
}

/// One end of a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Position {
    /// Counted from 1.
    pub line: u64,
    /// Counted from 1; `null` when the place is whole lines.
    #[serde(deserialize_with = "written")]
    pub column: Option<u64>,
}

/// Which side of a change a place is on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// The file as the change left it.
    #[default]
    After,
    /// The file before the change: removed lines.
    Before,
}

/// A place in a commit's change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Place {
    pub path: RepoFile,
    pub start: Position,
    pub end: Position,
    pub side: Side,
    /// What stands there, read from the commit and never written by a person.
    pub text: String,
}

/// What a case expects of a rule: the key its case file gives, and that key's
/// value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", content = "expected", rename_all = "lowercase")]
pub enum Expected {
    /// The verdict.
    Result(Verdict),
    /// Whether the rule applies at all.
    Relevant(Applicability),
    /// What its rationale says.
    Rationale(ExpectationText),
    /// Where it is violated.
    At(Place),
}

/// One expectation of a case, and what llmlint said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Expectation {
    pub rule: RuleRef,
    #[serde(flatten)]
    pub expected: Expected,
    /// Whether it held; `null` when the case ended before it was decided.
    #[serde(deserialize_with = "written")]
    pub met: Option<ExpectationResult>,
    /// The outcome llmlint gave the rule.
    #[serde(deserialize_with = "written")]
    pub actual: Option<Outcome>,
    /// The rationale llmlint gave.
    #[serde(deserialize_with = "written")]
    pub rationale: Option<String>,
    /// The violations llmlint gave.
    pub violations: Vec<Violation>,
    /// Why it did or did not hold.
    #[serde(deserialize_with = "written")]
    pub reason: Option<String>,
    /// Every place llmlint named, for `at` alone.
    pub cited: Vec<Place>,
}

/// One conversation of a case's lint run, briefly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CaseConversation {
    /// Which of the lint run's `conversations`, from 0.
    pub index: u32,
    /// The rules judged in it.
    pub rules: Vec<RuleId>,
    pub state: ConversationState,
}

/// One case, as one suite run ran it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaseRun {
    pub name: CaseName,
    /// The commit's subject line.
    #[serde(deserialize_with = "written")]
    pub subject: Option<String>,
    pub commit: CommitId,
    /// The commit's parent; `null` for a root commit.
    #[serde(deserialize_with = "written")]
    pub base: Option<CommitId>,
    /// The pull request whose history holds the commit, where the case names one.
    #[serde(deserialize_with = "written")]
    pub pull_request: Option<PullRequest>,
    /// Where a person can read the commit.
    #[serde(deserialize_with = "written")]
    pub url: Option<Url>,
    /// llmlint-test's own word for how it ended: shown, never interpreted.
    pub status: CaseStatus,
    /// Why it ended without the result its status implies, as the report says
    /// it; `null` when there is nothing to say.
    #[serde(deserialize_with = "written")]
    pub reason: Option<String>,
    /// Whether it answered as expected.
    pub passed: CaseResult,
    pub seconds: f64,
    /// The id of its llmlint run; `null` where llmlint never ran.
    #[serde(deserialize_with = "written")]
    pub lint_run: Option<RunId>,
    pub conversations: Vec<CaseConversation>,
    pub expectations: Vec<Expectation>,
}

/// One execution of llmlint-test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SuiteRow {
    pub id: SuiteId,
    pub started: Timestamp,
    #[serde(deserialize_with = "written")]
    pub finished: Option<Timestamp>,
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    /// The directory it ran in.
    #[serde(deserialize_with = "written")]
    pub directory: Option<Directory>,
    /// llmlint-test's version.
    pub tool_version: ToolVersion,
    #[serde(deserialize_with = "written")]
    pub llmlint_version: Option<ToolVersion>,
    /// The labels the harness's own history holds for it.
    pub harness_labels: BTreeMap<LabelKey, LabelValue>,
    /// How many cases it ran. A `test-suite` holds the cases themselves too, as
    /// `cases`.
    pub case_count: u64,
    /// How many of them answered as expected.
    pub passed_count: u64,
    /// The discovery plugin it came through, `local` being this machine's own
    /// history. llmlint-test writes the registered name over whatever a
    /// `test-discovery-answer` gives.
    pub discovered_by: DiscoveredBy,
}

/// One case and what its expectations say of one rule, for showing the rule by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Example {
    /// The rule's id; `null` for a rule no config declares.
    #[serde(deserialize_with = "written")]
    pub rule_id: Option<RuleId>,
    /// The rule's name.
    pub rule: RuleName,
    /// What the rule should say of the change.
    pub verdict: Verdict,
    /// The case's name.
    pub case: CaseName,
    /// The commit's subject line.
    #[serde(deserialize_with = "written")]
    pub subject: Option<String>,
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    pub commit: CommitId,
    /// The commit's parent; `null` for a root commit.
    #[serde(deserialize_with = "written")]
    pub base: Option<CommitId>,
    /// The pull request whose history holds the commit, where the case names one.
    #[serde(deserialize_with = "written")]
    pub pull_request: Option<PullRequest>,
    /// Where a person can read the commit.
    #[serde(deserialize_with = "written")]
    pub url: Option<Url>,
    /// The paths the commit changed.
    pub files: Vec<FilePath>,
    /// The commit's own change, as a diff.
    pub patch: String,
    /// Where the case expects the rule to be violated, empty when it says
    /// nothing.
    pub at: Vec<Place>,
    /// What the case expects the rule's rationale to say, empty when it says
    /// nothing.
    pub rationales: Vec<ExpectationText>,
}

/// Passing and failing examples of rules, complete on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleExamples {
    pub schema_version: SchemaVersion,
    pub examples: Vec<Example>,
}

/// A page of suite runs, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestSuites {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
    pub rows: Vec<SuiteRow>,
    /// Asks for the next page; `null` on the last.
    #[serde(deserialize_with = "written")]
    pub next_cursor: Option<PageCursor>,
    /// How many rows every page holds together.
    pub total: u64,
}

/// One suite run, with every case it ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TestSuite {
    pub schema_version: SchemaVersion,
    #[serde(flatten)]
    pub row: SuiteRow,
    /// Every case it ran, in the order it ran them; `case_count` is how many.
    pub cases: Vec<CaseRun>,
}

/// One run of a case, briefly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecentCase {
    /// The suite run's id.
    pub suite: SuiteId,
    pub timestamp: Timestamp,
    /// llmlint-test's own word for how it ended: shown, never interpreted.
    pub status: CaseStatus,
    pub passed: CaseResult,
}

/// One case and how it has fared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CaseRow {
    pub name: CaseName,
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    /// The commit's subject line.
    #[serde(deserialize_with = "written")]
    pub subject: Option<String>,
    pub commit: CommitId,
    /// The commit's parent; `null` for a root commit.
    #[serde(deserialize_with = "written")]
    pub base: Option<CommitId>,
    /// The pull request whose history holds the commit, where the case names one.
    #[serde(deserialize_with = "written")]
    pub pull_request: Option<PullRequest>,
    /// Where a person can read the commit.
    #[serde(deserialize_with = "written")]
    pub url: Option<Url>,
    /// The rules it expects something of.
    pub rules: Vec<RuleRef>,
    /// How its latest run ended, in llmlint-test's own word: shown, never
    /// interpreted.
    pub status: CaseStatus,
    /// Whether its latest run answered as expected.
    pub passed: CaseResult,
    /// When its latest run was.
    pub last_run: Timestamp,
    /// Its newest 20 runs, oldest first.
    pub recent: Vec<RecentCase>,
}

/// A page of cases, with how each has fared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestCases {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
    pub rows: Vec<CaseRow>,
    /// Asks for the next page; `null` on the last.
    #[serde(deserialize_with = "written")]
    pub next_cursor: Option<PageCursor>,
    /// How many rows every page holds together.
    pub total: u64,
}

/// One run of one case, with the suite run it was part of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaseRunInSuite {
    /// The suite run's id.
    pub suite: SuiteId,
    pub timestamp: Timestamp,
    #[serde(flatten)]
    pub run: CaseRun,
}

/// One case and a page of its runs, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TestCase {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
    #[serde(flatten)]
    pub row: CaseRow,
    pub runs: Vec<CaseRunInSuite>,
    /// Asks for the next page of `runs`; `null` on the last.
    #[serde(deserialize_with = "written")]
    pub next_cursor: Option<PageCursor>,
    /// How many `runs` every page holds together.
    pub total: u64,
}

/// One time a test judged a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestEvaluation {
    /// The suite run's id.
    pub suite: SuiteId,
    /// The case's name.
    pub case: CaseName,
    pub timestamp: Timestamp,
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    pub commit: CommitId,
    /// Where a person can read the commit.
    #[serde(deserialize_with = "written")]
    pub url: Option<Url>,
    /// The paths the commit changed.
    pub files: Vec<FilePath>,
    pub outcome: Outcome,
    #[serde(deserialize_with = "written")]
    pub rationale: Option<String>,
    pub violations: Vec<Violation>,
    /// Which wording was judged.
    #[serde(deserialize_with = "written")]
    pub definition_digest: Option<Digest>,
}

/// Every time a test judged one rule: a page of them, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestEvaluations {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
    pub rule: RuleRef,
    /// Its wordings, newest first.
    pub versions: Vec<RuleVersion>,
    pub counts: Counts,
    pub evaluations: Vec<TestEvaluation>,
    /// Asks for the next page of `evaluations`; `null` on the last.
    #[serde(deserialize_with = "written")]
    pub next_cursor: Option<PageCursor>,
    /// How many `evaluations` every page holds together.
    pub total: u64,
}

/// What part of a case's lint run to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LintPart {
    /// The run itself.
    Run,
    /// Its diff.
    Diff,
    /// One of its conversations.
    Conversation,
}

/// Why llmlint could not be asked about a case's lint run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LintUnavailable {
    /// The case never ran llmlint.
    NoLintRun,
    /// The run is gone.
    Missing,
    /// The llmlint here is older than the one that can answer; `needs` names it.
    OlderLlmlint,
    /// The discovery plugin that holds it did not answer.
    Unreachable,
}

/// The lint run behind one case of one suite run, or a part of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TestLint {
    pub schema_version: SchemaVersion,
    /// The suite run's id.
    pub suite: SuiteId,
    /// The case's name.
    pub case: CaseName,
    /// Which of `run`, `diff` and `conversation` is given.
    pub what: LintPart,
    #[serde(deserialize_with = "written")]
    pub run: Option<LlmlintRun>,
    #[serde(deserialize_with = "written")]
    pub diff: Option<LlmlintDiff>,
    #[serde(deserialize_with = "written")]
    pub conversation: Option<LlmlintConversation>,
    /// Why none is given; `null` when one is.
    #[serde(deserialize_with = "written")]
    pub unavailable: Option<LintUnavailable>,
    /// The llmlint version `older-llmlint` asks for.
    #[serde(deserialize_with = "written")]
    pub needs: Option<ToolVersion>,
}

/// The disk one repository's suite runs take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RepositoryTestUsage {
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<RepositoryId>,
    pub suites: u64,
    pub bytes: u64,
}

/// The disk suite runs take: this machine's own, and apart from it what is
/// indexed from each discovery plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestUsage {
    pub schema_version: SchemaVersion,
    /// The history directory.
    pub directory: Directory,
    pub bytes: u64,
    pub suites: u64,
    /// The part of `bytes` that the suites' lint runs take.
    pub lint_bytes: u64,
    /// When the oldest suite run was; `null` when there is none.
    #[serde(deserialize_with = "written")]
    pub oldest: Option<Timestamp>,
    /// When the newest suite run was; `null` when there is none.
    #[serde(deserialize_with = "written")]
    pub newest: Option<Timestamp>,
    pub repositories: Vec<RepositoryTestUsage>,
    pub discovered: Vec<DiscoveredUsage>,
}

/// What a prune removes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestPrune {
    pub schema_version: SchemaVersion,
    pub suites: u64,
    /// The suites' lint runs.
    pub runs: u64,
    pub bytes: u64,
    /// Whether it was removed, rather than only counted.
    pub applied: PruneMode,
}

/// Where each discovery plugin stands after being asked for what is new.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestRefresh {
    pub schema_version: SchemaVersion,
    pub discovery: Vec<Discovery>,
}

/// What llmlint-test writes to a discovery plugin, as one JSON document on its
/// standard input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "request", rename_all = "kebab-case")]
pub enum TestDiscoveryRequest {
    /// Asks for the suite runs recorded since `cursor`.
    Discover {
        schema_version: SchemaVersion,
        /// The `cursor` the plugin last answered with; `null` the first time.
        #[serde(deserialize_with = "written")]
        cursor: Option<DiscoveryCursor>,
    },
    /// Asks for the lint run behind one case of a suite run it gave.
    Read {
        schema_version: SchemaVersion,
        /// The suite run's id.
        suite: SuiteId,
        /// The case's name.
        case: CaseName,
        what: LintPart,
        /// Which of the lint run's `conversations`, from 0; `null` for a `run` or
        /// a `diff`.
        #[serde(deserialize_with = "written")]
        index: Option<u32>,
    },
}

/// One time a test judged a rule, with the rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleEvaluation {
    pub rule: RuleRef,
    #[serde(flatten)]
    pub evaluation: TestEvaluation,
}

/// The text behind one `definition_digest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Wording {
    pub rule: RuleRef,
    pub digest: Digest,
    pub description: String,
}

/// What a discovery plugin found: its answer to `discover`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct TestDiscovered {
    pub schema_version: SchemaVersion,
    /// Suite runs recorded since the request's `cursor`.
    pub suites: Vec<TestSuite>,
    /// Every rule judged in those suite runs, one no case expects anything of
    /// included.
    pub evaluations: Vec<RuleEvaluation>,
    /// The wording behind every `definition_digest` in `evaluations`: an answer
    /// naming one it does not carry here, for that rule, is refused.
    pub wordings: Vec<Wording>,
    /// What the next `discover` should carry to get only what is newer.
    #[serde(deserialize_with = "written")]
    pub cursor: Option<DiscoveryCursor>,
    /// Whether there is already more to ask for.
    pub more: Continuation,
}

impl<'de> Deserialize<'de> for TestDiscovered {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Answer {
            schema_version: SchemaVersion,
            suites: Vec<TestSuite>,
            evaluations: Vec<RuleEvaluation>,
            wordings: Vec<Wording>,
            #[serde(deserialize_with = "written")]
            cursor: Option<DiscoveryCursor>,
            more: Continuation,
        }
        let answer = Answer::deserialize(deserializer)?;
        let carried: BTreeSet<_> = answer
            .wordings
            .iter()
            .map(|wording| (&wording.rule.id, &wording.rule.name, &wording.digest))
            .collect();
        for RuleEvaluation { rule, evaluation } in &answer.evaluations {
            let Some(digest) = &evaluation.definition_digest else {
                continue;
            };
            if !carried.contains(&(&rule.id, &rule.name, digest)) {
                return Err(de::Error::custom(format!(
                    "the evaluation of rule {} by case {:?} names wording {}, which `wordings` \
                     does not carry",
                    rule.id.as_ref().map_or(&*rule.name, RuleId::as_str),
                    &*evaluation.case,
                    digest.as_str()
                )));
            }
        }
        Ok(TestDiscovered {
            schema_version: answer.schema_version,
            suites: answer.suites,
            evaluations: answer.evaluations,
            wordings: answer.wordings,
            cursor: answer.cursor,
            more: answer.more,
        })
    }
}

/// The answer to a `read`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TestRead {
    pub schema_version: SchemaVersion,
    pub lint: TestLint,
}

/// The answer to any request a discovery plugin cannot serve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestDiscoveryRefusal {
    pub schema_version: SchemaVersion,
    pub error: DiscoveryError,
}

/// What a discovery plugin writes back, as one JSON document on its standard
/// output. Which answer it is shows in its members: `error` is read first, then
/// `lint`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum TestDiscoveryAnswer {
    Error(TestDiscoveryRefusal),
    Lint(Box<TestRead>),
    Discovered(TestDiscovered),
}

// By member rather than `untagged`, whose only error is that no variant matched:
// a plugin's author needs to be told which member is wrong.
impl<'de> Deserialize<'de> for TestDiscoveryAnswer {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let answer = Value::deserialize(deserializer)?;
        let holds = |member: &str| answer.get(member).is_some();
        if holds("error") {
            serde_json::from_value(answer).map(TestDiscoveryAnswer::Error)
        } else if holds("lint") {
            serde_json::from_value(answer).map(TestDiscoveryAnswer::Lint)
        } else {
            serde_json::from_value(answer).map(TestDiscoveryAnswer::Discovered)
        }
        .map_err(de::Error::custom)
    }
}

/// Every document: its type, its name on the command line and in the bundle, and
/// nothing else, so none can be declared without a schema.
macro_rules! documents {
    ($($(#[doc = $doc:literal])+ $type:ident = $name:literal,)+) => {
        /// A document's name.
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, clap::ValueEnum,
        )]
        pub enum DocumentName {
            $($(#[doc = $doc])+ #[serde(rename = $name)] #[value(name = $name)] $type,)+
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
    /// Passing and failing examples of rules.
    RuleExamples = "rule-examples",
    /// A page of suite runs.
    TestSuites = "test-suites",
    /// One suite run, with every case it ran.
    TestSuite = "test-suite",
    /// A page of cases, with how each has fared.
    TestCases = "test-cases",
    /// One case and its runs.
    TestCase = "test-case",
    /// Every time a test judged one rule.
    TestEvaluations = "test-evaluations",
    /// The lint run behind one case of one suite run.
    TestLint = "test-lint",
    /// The disk suite runs take.
    TestUsage = "test-usage",
    /// What a prune removes.
    TestPrune = "test-prune",
    /// Where each discovery plugin stands after a refresh.
    TestRefresh = "test-refresh",
    /// What llmlint-test writes to a discovery plugin.
    TestDiscoveryRequest = "test-discovery-request",
    /// What a discovery plugin writes back.
    TestDiscoveryAnswer = "test-discovery-answer",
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
    let properties: Map<String, Value> = DocumentName::ALL
        .iter()
        .map(|name| {
            let schema = name.define(&mut generator);
            (name.as_str().to_string(), schema.to_value())
        })
        .collect();
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "Documents",
        "description": "Every llmlint-test document, by name.",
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

    const SCHEMAS: &str = "schemas/documents";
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

    /// A commit is named by its full id wherever a document holds one: a branch or
    /// a shortened id would name another commit later.
    #[test]
    fn a_commit_is_its_full_id() {
        for (stem, at) in [
            ("rule-examples", "/examples/0/commit"),
            ("rule-examples", "/examples/0/base"),
            ("test-suite", "/cases/0/commit"),
            ("test-suite", "/cases/0/base"),
            ("test-cases", "/rows/0/commit"),
            ("test-cases", "/rows/0/base"),
            ("test-evaluations", "/evaluations/0/commit"),
        ] {
            let (_, name, document) = examples().into_iter().find(|e| e.0 == stem).unwrap();
            for no_id in ["main", "3807c68", ""] {
                let mut altered = document.clone();
                *altered.pointer_mut(at).unwrap() = json!(no_id);
                assert!(name.round_trip(&altered).is_err(), "{stem}: {at} {no_id:?}");
                assert!(
                    !jsonschema::is_valid(&schema(name), &altered),
                    "{stem}: the schema takes {at} {no_id:?}"
                );
            }
        }
    }

    /// A status is one word: one a later llmlint-test adds is read, text is not.
    #[test]
    fn a_status_is_a_word_of_any_version() {
        for (stem, at) in [
            ("test-suite", "/cases/0/status"),
            ("test-cases", "/rows/0/status"),
            ("test-cases", "/rows/0/recent/0/status"),
        ] {
            let (_, name, document) = examples().into_iter().find(|e| e.0 == stem).unwrap();
            for (status, is_one) in [
                ("passed", true),
                ("timed-out", true),
                ("", false),
                ("It passed.", false),
            ] {
                let mut altered = document.clone();
                *altered.pointer_mut(at).unwrap() = json!(status);
                assert_eq!(
                    name.round_trip(&altered).is_ok(),
                    is_one,
                    "{stem}: {at} {status:?}"
                );
                assert_eq!(
                    jsonschema::is_valid(&schema(name), &altered),
                    is_one,
                    "{stem}: the schema on {at} {status:?}"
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
        check::<SuiteId>(&["20260706T101500Z-a1b2c"], &["", "two words"]);
        check::<DiscoveredBy>(&["local", "build-server"], &["", "two\nlines"]);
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

    /// llmlint may judge a rule no case expects anything of, and the plugin that
    /// found it is the only one who can say what came of it.
    #[test]
    fn a_discovery_answer_keeps_what_was_judged_beside_what_was_expected() {
        let answer = example("test-discovery-answer");
        let expected: Vec<&Value> = answer["suites"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|suite| suite["cases"].as_array().unwrap())
            .flat_map(|case| case["expectations"].as_array().unwrap())
            .map(|expectation| &expectation["rule"]["id"])
            .collect();
        let read = DocumentName::TestDiscoveryAnswer
            .round_trip(&answer)
            .unwrap();
        let unexpected = read["evaluations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|evaluation| !expected.contains(&&evaluation["rule"]["id"]))
            .expect("the example judges a rule no case expects anything of");
        assert_eq!(unexpected["outcome"], "fail");
        assert!(unexpected["rationale"].is_string());
        assert_eq!(unexpected["violations"].as_array().unwrap().len(), 1);
        let wording = read["wordings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|wording| wording["digest"] == unexpected["definition_digest"])
            .expect("its wording is carried");
        assert_eq!(wording["rule"]["id"], unexpected["rule"]["id"]);
        assert!(!wording["description"].as_str().unwrap().is_empty());
    }

    #[test]
    fn a_discovery_answer_naming_a_wording_it_does_not_carry_is_refused() {
        let answer = example("test-discovery-answer");
        let refused = |answer: &Value| {
            DocumentName::TestDiscoveryAnswer
                .round_trip(answer)
                .unwrap_err()
                .to_string()
        };

        let mut dropped = answer.clone();
        let gone = dropped["wordings"].as_array_mut().unwrap().remove(0);
        let message = refused(&dropped);
        assert!(
            message.contains(gone["digest"].as_str().unwrap()),
            "{message}"
        );
        assert!(message.contains("`wordings`"), "{message}");

        // A wording is one rule's: another rule's of the same digest is no answer.
        let mut anothers = answer.clone();
        anothers["wordings"][0]["rule"] = anothers["wordings"][1]["rule"].clone();
        refused(&anothers);

        // An evaluation whose wording was never recorded names none.
        let mut unrecorded = dropped;
        for evaluation in unrecorded["evaluations"].as_array_mut().unwrap() {
            if evaluation["definition_digest"] == gone["digest"] {
                evaluation["definition_digest"] = Value::Null;
            }
        }
        assert_eq!(
            DocumentName::TestDiscoveryAnswer
                .round_trip(&unrecorded)
                .unwrap(),
            unrecorded
        );
    }

    #[test]
    fn a_refused_document_says_why() {
        let mut later = example("test-prune");
        later["schema_version"] = json!(2);
        let error = DocumentName::TestPrune.round_trip(&later).unwrap_err();
        assert!(error.to_string().contains("schema_version is 2"), "{error}");
    }
}
