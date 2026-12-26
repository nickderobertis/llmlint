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
macro_rules! patterned {
    ($(#[doc = $doc:literal])+ $name:ident, $pattern:expr) => {
        $(#[doc = $doc])+
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
    pub file: Option<String>,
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
    /// `host/owner/name/path` where the file lives in a hosted repository,
    /// whether it was read from a checkout or from a plugin address naming that
    /// repository; else the plugin address without its pin; else `local:` and
    /// the absolute path.
    pub id: String,
    pub kind: SourceKind,
    /// The hosted repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<String>,
    /// The file's path: in its repository, else on its machine.
    #[serde(deserialize_with = "written")]
    pub path: Option<String>,
    /// The commit, branch or tag the file was read at.
    #[serde(deserialize_with = "written")]
    pub r#ref: Option<String>,
    /// The version the file declares.
    #[serde(deserialize_with = "written")]
    pub version: Option<String>,
    /// The version the config asked for (the `1` of `…@1`).
    #[serde(deserialize_with = "written")]
    pub pin: Option<String>,
    /// Where a person can read the file.
    #[serde(deserialize_with = "written")]
    pub url: Option<String>,
}

/// One field of a rule that a config changed from what the rule's source says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleOverride {
    /// The field's name, as a config spells it.
    pub field: String,
    /// The file that changed it.
    pub source: Source,
    /// Where in that file, counted from 1.
    #[serde(deserialize_with = "written")]
    pub line: Option<u64>,
    /// Where a person can read that line.
    #[serde(deserialize_with = "written")]
    pub url: Option<String>,
}

/// The globs that say which files a rule covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleFiles {
    pub include: Vec<String>,
    /// Taken from what `include` selects.
    pub exclude: Vec<String>,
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
    pub rationale: bool,
    /// Whether every violation must name a file and a line.
    pub require_line_attribution: bool,
    /// The file that declares it.
    pub source: Source,
    /// Where in that file, counted from 1.
    #[serde(deserialize_with = "written")]
    pub line: Option<u64>,
    /// Where a person can read that line.
    #[serde(deserialize_with = "written")]
    pub url: Option<String>,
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
    pub repository: Option<String>,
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
    pub name: String,
    pub state: DiscoveryState,
    /// Why it is unavailable; `null` when `ok`.
    #[serde(deserialize_with = "written")]
    pub reason: Option<DiscoveryReason>,
    /// How long it asked to be left alone.
    #[serde(deserialize_with = "written")]
    pub retry_after_seconds: Option<u64>,
    /// The names of the variables its entry asks for that are not set.
    pub missing_env: Vec<String>,
    /// When it last answered; `null` if never.
    #[serde(deserialize_with = "written")]
    pub last_reached: Option<Timestamp>,
    /// Whether the last refresh stopped with more to fetch.
    pub more: bool,
}

/// One file of a judged diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiffFile {
    pub path: String,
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
    pub base_url: Option<String>,
    #[serde(deserialize_with = "written")]
    pub head_url: Option<String>,
    /// Where a person can read the change.
    #[serde(deserialize_with = "written")]
    pub compare_url: Option<String>,
    pub files: Vec<DiffFile>,
    /// Whether the diff's text is kept (`history-diff` gives it).
    pub patch: bool,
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
    pub id: String,
    pub timestamp: Timestamp,
    pub command: CommandName,
    #[serde(deserialize_with = "written")]
    pub llmlint_version: Option<String>,
    #[serde(deserialize_with = "written")]
    pub exit_code: Option<i32>,
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<String>,
    /// The directory it ran in.
    #[serde(deserialize_with = "written")]
    pub directory: Option<String>,
    pub counts: Counts,
    /// The change it judged; `null` when it judged whole files, or when that was
    /// never recorded (`recorded` tells the two apart).
    #[serde(deserialize_with = "written")]
    pub diff: Option<DiffFacts>,
    /// The labels the caller gave the run.
    pub labels: BTreeMap<String, String>,
    /// The labels the harness's own history holds for it.
    pub harness_labels: BTreeMap<String, String>,
    pub recorded: Recorded,
    /// The discovery plugin it came through, `local` being this machine's own
    /// history. llmlint writes the registered name over whatever a
    /// `discovery-answer` gives.
    pub discovered_by: String,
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
    pub harness: Option<String>,
    #[serde(deserialize_with = "written")]
    pub model: Option<String>,
    /// The harness's session id.
    #[serde(deserialize_with = "written")]
    pub session: Option<String>,
    /// The project the harness's history files it under.
    #[serde(deserialize_with = "written")]
    pub project: Option<String>,
    /// The directory of that history.
    #[serde(deserialize_with = "written")]
    pub history_dir: Option<String>,
    /// The records that history holds for it.
    pub history_ids: Vec<String>,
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

/// One judge's answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Judge {
    /// Whether it found the rule to apply; when not, `holds` means nothing.
    pub relevant: bool,
    pub holds: bool,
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
    pub skip_reason: Option<String>,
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
    pub repository: Option<String>,
    /// The directory of its latest run.
    #[serde(deserialize_with = "written")]
    pub directory: Option<String>,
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
    pub next_cursor: Option<String>,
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
    pub run: String,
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
    pub run: String,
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
    pub run: String,
    pub timestamp: Timestamp,
    pub outcome: Outcome,
}

/// One rule and how it has fared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RuleRow {
    pub definition: RuleDefinition,
    /// The repositories it was evaluated in.
    pub repositories: Vec<String>,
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
    pub next_cursor: Option<String>,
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
    pub run: String,
    pub timestamp: Timestamp,
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<String>,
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
    pub next_cursor: Option<String>,
    /// How many `evaluations` every page holds together.
    pub total: u64,
}

/// The disk one repository's history takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RepositoryUsage {
    /// The repository, as `host/owner/name`.
    #[serde(deserialize_with = "written")]
    pub repository: Option<String>,
    pub runs: u64,
    pub bytes: u64,
}

/// The disk what is indexed from one discovery plugin takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredUsage {
    /// The discovery plugin's name.
    pub name: String,
    pub bytes: u64,
}

/// The disk history takes: this machine's own, and apart from it what is indexed
/// from each discovery plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryUsage {
    pub schema_version: SchemaVersion,
    /// The history directory.
    pub directory: String,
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
    pub applied: bool,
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
        cursor: Option<String>,
    },
    /// Asks for the text behind one run it gave.
    Read {
        schema_version: SchemaVersion,
        /// The run's id.
        run: String,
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
    pub cursor: Option<String>,
    /// Whether there is already more to ask for.
    pub more: bool,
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
