//! What a question about past suite runs asks: the command line's own arguments,
//! as the typed values the SDK takes.

use std::borrow::Cow;
use std::num::NonZeroU32;
use std::str::FromStr;

use clap::{Args, ValueEnum};
use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize};

use crate::documents::{
    patterned, CaseResult, CaseStatus, Directory, DiscoveredBy, PageCursor, PruneMode,
    RepositoryId, RuleId, SuiteId, SuiteRow, Timestamp,
};
use crate::error::{Error, Result};
use crate::names::{CaseName, RuleName};

/// The days a list covers when it names no dates.
pub const DEFAULT_DAYS: u64 = 90;

/// The rows a page holds when a question does not say.
pub const DEFAULT_LIMIT: usize = 100;

/// Read an argument as the type that holds it.
fn held<T: TryFrom<String, Error = String>>(text: &str) -> std::result::Result<T, String> {
    T::try_from(text.to_string())
}

patterned!(
    /// A oneharness session, by its name or by the id of one of its records.
    SessionId,
    r"^\S+$"
);

/// A type written as one string.
macro_rules! spelled {
    ($name:ident, $doc:literal) => {
        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(text: String) -> std::result::Result<Self, String> {
                text.parse()
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> String {
                value.as_str().to_string()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({"description": $doc, "type": "string"})
            }
        }
    };
}

/// A day (`2026-07-05`) or a moment (`2026-07-05T14:22:10Z`), in UTC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Moment {
    /// A whole day: its first second, held as a moment.
    Day(Timestamp),
    /// A moment.
    Instant(Timestamp),
}

spelled!(
    Moment,
    "A day (`2026-07-05`) or a moment (`2026-07-05T14:22:10Z`), in UTC."
);

impl Moment {
    /// The first second of it.
    pub fn start(&self) -> &Timestamp {
        match self {
            Moment::Day(at) | Moment::Instant(at) => at,
        }
    }

    /// The text it is read from.
    pub fn as_str(&self) -> &str {
        match self {
            Moment::Day(at) => date(at),
            Moment::Instant(at) => at.as_str(),
        }
    }

    /// Whether `at` is in it or earlier.
    fn reaches(&self, at: &Timestamp) -> bool {
        match self {
            Moment::Day(day) => date(at) <= date(day),
            Moment::Instant(last) => at <= last,
        }
    }
}

/// The day a moment is in.
fn date(at: &Timestamp) -> &str {
    at.as_str().split('T').next().unwrap_or_default()
}

impl FromStr for Moment {
    type Err = String;

    fn from_str(text: &str) -> std::result::Result<Self, String> {
        if let Ok(day) = Timestamp::try_from(format!("{text}T00:00:00Z")) {
            return Ok(Moment::Day(day));
        }
        held(text).map(Moment::Instant).map_err(|_| {
            format!(
                "{text:?} is no date: give a day (2026-07-05) or a UTC moment \
                 (2026-07-05T14:22:10Z)"
            )
        })
    }
}

/// A rule, by its id or by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum RuleSelector {
    /// The one rule of this id.
    Id(RuleId),
    /// Every rule of this name.
    Name(RuleName),
}

spelled!(
    RuleSelector,
    "A rule, by its id (`<source id>#<name>`) or by its name."
);

impl RuleSelector {
    /// The id or the name.
    pub fn as_str(&self) -> &str {
        match self {
            RuleSelector::Id(id) => id.as_str(),
            RuleSelector::Name(name) => name,
        }
    }

    pub(crate) fn selects(&self, id: Option<&RuleId>, name: &RuleName) -> bool {
        match self {
            RuleSelector::Id(asked) => Some(asked) == id,
            RuleSelector::Name(asked) => asked == name,
        }
    }
}

impl FromStr for RuleSelector {
    type Err = String;

    fn from_str(text: &str) -> std::result::Result<Self, String> {
        if text.contains('#') {
            return held(text).map(RuleSelector::Id);
        }
        RuleName::try_from(text)
            .map(RuleSelector::Name)
            .map_err(|e| format!("{e}, nor is it a rule's id (<source id>#<name>)"))
    }
}

/// A repository, by its hosted name, or by its directory where it has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum RepositorySelector {
    /// `host/owner/name`.
    Hosted(RepositoryId),
    /// The absolute directory of a repository with no hosted `origin`.
    Local(Directory),
}

spelled!(
    RepositorySelector,
    "A repository: `host/owner/name`, or its absolute directory where it has no hosted `origin`."
);

impl RepositorySelector {
    /// The hosted name or the directory.
    pub fn as_str(&self) -> &str {
        match self {
            RepositorySelector::Hosted(id) => id.as_str(),
            RepositorySelector::Local(directory) => directory.as_str(),
        }
    }

    pub(crate) fn selects(
        &self,
        repository: Option<&RepositoryId>,
        directory: Option<&Directory>,
    ) -> bool {
        match self {
            RepositorySelector::Hosted(asked) => Some(asked) == repository,
            RepositorySelector::Local(asked) => repository.is_none() && Some(asked) == directory,
        }
    }
}

impl FromStr for RepositorySelector {
    type Err = String;

    fn from_str(text: &str) -> std::result::Result<Self, String> {
        held(text)
            .map(RepositorySelector::Local)
            .or_else(|_: String| held(text).map(RepositorySelector::Hosted))
            .map_err(|_: String| {
                format!(
                    "{text:?} is neither a hosted repository (host/owner/name) nor an absolute \
                     directory"
                )
            })
    }
}

/// Whether to keep to what answered as expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AsExpected {
    /// Every expectation held.
    Yes,
    /// One did not hold, or was never decided.
    No,
}

impl AsExpected {
    pub(crate) fn takes(self, result: CaseResult) -> bool {
        (self == AsExpected::Yes) == (result == CaseResult::AsExpected)
    }
}

/// Which repositories count.
#[derive(Debug, Clone, Default, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct Repositories {
    /// Only this repository: `host/owner/name`, or its absolute directory where it
    /// has no hosted `origin` (repeatable, any of them).
    #[arg(long, value_name = "REPOSITORY")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repository: Vec<RepositorySelector>,
}

impl Repositories {
    pub(crate) fn takes(&self, row: &SuiteRow) -> bool {
        self.repository.is_empty()
            || self
                .repository
                .iter()
                .any(|r| r.selects(row.repository.as_ref(), row.directory.as_ref()))
    }
}

/// How a case must have ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct Ended {
    /// Only cases that ended this way: `passed`, `failed`, `refused` or `errored`
    /// (repeatable, any of them).
    #[arg(long, value_name = "STATUS", value_parser = held::<CaseStatus>)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status: Vec<CaseStatus>,
    /// Only what answered as expected, or only what did not.
    #[arg(long, value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_expected: Option<AsExpected>,
}

impl Ended {
    pub(crate) fn has_status(&self, status: &CaseStatus) -> bool {
        self.status.is_empty() || self.status.contains(status)
    }

    pub(crate) fn takes(&self, status: &CaseStatus, result: CaseResult) -> bool {
        self.has_status(status) && self.as_expected.is_none_or(|asked| asked.takes(result))
    }
}

/// Which source counts, and all of `history refresh`'s question.
#[derive(Debug, Clone, Default, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredByQuery {
    /// Only what came through this: `local`, this machine's own suite runs, or the name
    /// of a discovery plugin.
    #[arg(long, value_name = "NAME", value_parser = held::<DiscoveredBy>)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discovered_by: Option<DiscoveredBy>,
}

/// Which moments count.
#[derive(Debug, Clone, Default, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct Dates {
    /// From this day or UTC moment on (`2026-07-05`, `2026-07-05T14:22:10Z`).
    /// Without it and `--until`, the last 90 days.
    #[arg(long, value_name = "DATE")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Moment>,
    /// Up to and including this day or UTC moment.
    #[arg(long, value_name = "DATE")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Moment>,
}

impl Dates {
    pub(crate) fn given(&self) -> bool {
        self.since.is_some() || self.until.is_some()
    }
}

/// Which page of a list to give.
#[derive(Debug, Clone, Default, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct Page {
    /// Start after the page that gave this as its `next_cursor`.
    #[arg(long, value_name = "CURSOR", value_parser = held::<PageCursor>)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<PageCursor>,
    /// Give at most this many [default: 100].
    #[arg(long, value_name = "N")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<NonZeroU32>,
}

impl Page {
    pub(crate) fn limit(&self) -> usize {
        self.limit.map_or(DEFAULT_LIMIT, |n| n.get() as usize)
    }
}

/// The order of a list of suite runs.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum SuiteSort {
    /// The latest first.
    #[default]
    Newest,
    /// The earliest first.
    Oldest,
    /// The most cases not as expected first.
    Unexpected,
}

/// The order of a list of cases.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum CaseSort {
    /// Those whose newest run was not as expected first, then the latest run first.
    #[default]
    Unexpected,
    /// The latest run first.
    Newest,
    /// The earliest newest run first.
    Oldest,
    /// By name.
    Name,
}

/// The order of one case's runs, or of one rule's evaluations.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum TimeSort {
    /// The latest first.
    #[default]
    Newest,
    /// The earliest first.
    Oldest,
}

/// Which suite runs to list. `rule` and `status` keep one that holds such a case,
/// and `as_expected` is then about those cases alone: `yes` when all of them
/// answered as expected, `no` when one did not.
#[derive(Debug, Clone, Default, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct SuitesQuery {
    #[command(flatten)]
    #[serde(flatten)]
    pub repositories: Repositories,
    /// Only with a case that expects something of this rule, by id or name
    /// (repeatable, any of them).
    #[arg(long, value_name = "RULE")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule: Vec<RuleSelector>,
    #[command(flatten)]
    #[serde(flatten)]
    pub ended: Ended,
    /// Only those whose id, repository, directory, labels or cases (name, subject,
    /// commit) hold this text, in any letter case.
    #[arg(long, value_name = "TEXT")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[command(flatten)]
    #[serde(flatten)]
    pub only: DiscoveredByQuery,
    #[command(flatten)]
    #[serde(flatten)]
    pub dates: Dates,
    /// The order of the list.
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub sort: SuiteSort,
    #[command(flatten)]
    #[serde(flatten)]
    pub page: Page,
}

/// One suite run.
#[derive(Debug, Clone, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct SuiteQuery {
    /// The suite run's id: a report's `history_id`.
    #[arg(value_name = "ID", value_parser = held::<SuiteId>)]
    pub id: SuiteId,
}

/// Which cases to list, by how each one's newest run went. Every case ever run is
/// listed, however long ago; with `since` or `until`, only those run then, as they
/// ran then.
#[derive(Debug, Clone, Default, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct CasesQuery {
    #[command(flatten)]
    #[serde(flatten)]
    pub repositories: Repositories,
    /// Only cases that expect something of this rule, by id or name (repeatable,
    /// any of them).
    #[arg(long, value_name = "RULE")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule: Vec<RuleSelector>,
    #[command(flatten)]
    #[serde(flatten)]
    pub ended: Ended,
    /// Only those whose name, subject, commit or repository holds this text, in any
    /// letter case.
    #[arg(long, value_name = "TEXT")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[command(flatten)]
    #[serde(flatten)]
    pub only: DiscoveredByQuery,
    #[command(flatten)]
    #[serde(flatten)]
    pub dates: Dates,
    /// The order of the list.
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub sort: CaseSort,
    #[command(flatten)]
    #[serde(flatten)]
    pub page: Page,
}

/// One case, and which of its runs to give.
#[derive(Debug, Clone, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct CaseQuery {
    /// The case's name.
    #[arg(value_name = "NAME", value_parser = held::<CaseName>)]
    pub name: CaseName,
    /// The case's repository, where two have a case of the name: `host/owner/name`,
    /// or its absolute directory where it has no hosted `origin`.
    #[arg(long, value_name = "REPOSITORY")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepositorySelector>,
    #[command(flatten)]
    #[serde(flatten)]
    pub ended: Ended,
    #[command(flatten)]
    #[serde(flatten)]
    pub only: DiscoveredByQuery,
    #[command(flatten)]
    #[serde(flatten)]
    pub dates: Dates,
    /// The order of its runs.
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub sort: TimeSort,
    #[command(flatten)]
    #[serde(flatten)]
    pub page: Page,
}

/// One rule, and which of the times a test judged it to give.
#[derive(Debug, Clone, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct EvaluationsQuery {
    /// The rule, by its id, or by its name where only one rule has it.
    #[arg(long, value_name = "RULE")]
    pub rule: RuleSelector,
    #[command(flatten)]
    #[serde(flatten)]
    pub repositories: Repositories,
    #[command(flatten)]
    #[serde(flatten)]
    pub ended: Ended,
    /// Only those whose case, commit, repository, files, rationale or violations
    /// hold this text, in any letter case.
    #[arg(long, value_name = "TEXT")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[command(flatten)]
    #[serde(flatten)]
    pub only: DiscoveredByQuery,
    #[command(flatten)]
    #[serde(flatten)]
    pub dates: Dates,
    /// The order of the evaluations.
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub sort: TimeSort,
    #[command(flatten)]
    #[serde(flatten)]
    pub page: Page,
}

/// One case of one suite run.
#[derive(Debug, Clone, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct CaseOfSuite {
    /// The suite run's id.
    #[arg(value_name = "SUITE", value_parser = held::<SuiteId>)]
    pub suite: SuiteId,
    /// The case's name.
    #[arg(value_name = "CASE", value_parser = held::<CaseName>)]
    pub case: CaseName,
}

/// Which lint run to give.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum RunQuery {
    /// The one behind a case.
    #[serde(deserialize_with = "a_case_alone")]
    Case(CaseOfSuite),
    /// The one a judge's oneharness session belongs to.
    Session {
        /// The session's name, or the id of one of its records.
        session: SessionId,
    },
}

/// A case and nothing beside it: a session given with one is refused, as on the
/// command line. `CaseOfSuite` cannot refuse it itself, being flattened elsewhere.
fn a_case_alone<'de, D: Deserializer<'de>>(given: D) -> std::result::Result<CaseOfSuite, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Alone {
        suite: SuiteId,
        case: CaseName,
    }
    let Alone { suite, case } = Alone::deserialize(given)?;
    Ok(CaseOfSuite { suite, case })
}

/// One conversation of one case's lint run.
#[derive(Debug, Clone, PartialEq, Eq, Args, Serialize, Deserialize, JsonSchema)]
pub struct ConversationQuery {
    #[command(flatten)]
    #[serde(flatten)]
    pub of: CaseOfSuite,
    /// Which of the case's `conversations`, from 0.
    #[arg(value_name = "INDEX")]
    pub index: u32,
}

/// Which suite runs a prune removes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PruneSuites {
    /// Those before a day or moment.
    Before(Moment),
    /// All but the newest this many of each repository.
    Keep(usize),
    /// These, one that is not there counting as already removed.
    Suite(Vec<SuiteId>),
}

/// What to prune, and whether to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PruneQuery {
    /// Which suite runs.
    #[serde(flatten)]
    pub suites: PruneSuites,
    /// Only this repository's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepositorySelector>,
    /// Remove them; without it nothing is removed.
    #[serde(default = "counted")]
    pub yes: PruneMode,
}

fn counted() -> PruneMode {
    PruneMode::Counted
}

/// The moments an answer covers, either end open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Window {
    pub since: Option<Timestamp>,
    pub until: Option<Moment>,
}

impl Window {
    pub fn covers(&self, at: &Timestamp) -> bool {
        self.since.as_ref().is_none_or(|since| at >= since)
            && self.until.as_ref().is_none_or(|until| until.reaches(at))
    }
}

/// Where a row stands in its list's order, ascending: unlike any other row's.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SortKey {
    pub rank: i64,
    pub moment: String,
    pub id: String,
}

/// What a cursor holds: the window its first page covered, so that a later page
/// covers the same, and the place of the last row given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub window: Window,
    pub last: SortKey,
}

impl Cursor {
    pub fn encode(&self) -> Result<PageCursor> {
        let text = [
            self.window.since.as_ref().map_or("", Timestamp::as_str),
            self.window.until.as_ref().map_or("", Moment::as_str),
            &self.last.rank.to_string(),
            &self.last.moment,
            &self.last.id,
        ]
        .join("~");
        PageCursor::try_from(text).map_err(Error::Usage)
    }

    pub fn decode(cursor: &PageCursor) -> Result<Cursor> {
        let refused = || {
            Error::Usage(format!(
                "{:?} is no cursor of this list; give a page's `next_cursor` back as it came",
                cursor.as_str()
            ))
        };
        let parts: Vec<&str> = cursor.as_str().splitn(5, '~').collect();
        let [since, until, rank, moment, id] = parts.as_slice() else {
            return Err(refused());
        };
        let open = |text: &str| match text {
            "" => Ok(None),
            at => at.parse::<Moment>().map(Some).map_err(|_| refused()),
        };
        Ok(Cursor {
            window: Window {
                since: open(since)?.map(|at| at.start().clone()),
                until: open(until)?,
            },
            last: SortKey {
                rank: rank.parse().map_err(|_| refused())?,
                moment: moment.to_string(),
                id: id.to_string(),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_covers_all_of_itself_and_a_moment_only_what_came_by_then() {
        let covers = |since: &str, until: &str, at: &str| {
            let window = Window {
                since: Some(since.parse::<Moment>().unwrap().start().clone()),
                until: Some(until.parse().unwrap()),
            };
            window.covers(&held(at).unwrap())
        };
        assert!(covers("2026-07-05", "2026-07-05", "2026-07-05T23:59:59.9Z"));
        assert!(!covers("2026-07-05", "2026-07-05", "2026-07-06T00:00:00Z"));
        let moment = "2026-07-05T14:22:10Z";
        assert!(covers(moment, moment, moment));
        assert!(!covers("2026-07-05", moment, "2026-07-05T14:22:10.5Z"));
        for text in ["", "yesterday", "2026-02-30", "2026-07-05T14:22:10+01:00"] {
            assert!(text.parse::<Moment>().is_err(), "{text}");
        }
    }

    #[test]
    fn a_lint_run_is_asked_for_by_a_case_or_a_session_and_not_by_both() {
        let read = |text: &str| serde_json::from_str::<RunQuery>(text);
        let by_case = read(r#"{"suite": "s-1", "case": "split"}"#).unwrap();
        assert!(matches!(by_case, RunQuery::Case(_)));
        let by_session = read(r#"{"session": "s"}"#).unwrap();
        assert!(matches!(by_session, RunQuery::Session { .. }));
        for refused in [
            r#"{"suite": "s-1", "case": "split", "session": "s"}"#,
            r#"{"suite": "s-1", "session": "s"}"#,
            r#"{"suite": "s-1"}"#,
        ] {
            assert!(read(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_cursor_reads_back_whole_and_a_made_up_one_is_refused() {
        let cursor = Cursor {
            window: Window {
                since: Some(held("2026-07-05T00:00:00Z").unwrap()),
                until: Some("2026-07-09".parse().unwrap()),
            },
            last: SortKey {
                rank: -3,
                moment: "2026-07-05T14:22:10Z".into(),
                id: "a~b".into(),
            },
        };
        assert_eq!(Cursor::decode(&cursor.encode().unwrap()).unwrap(), cursor);
        for text in ["nope", "x~~0~a~b", "~~many~a~b"] {
            assert!(Cursor::decode(&held(text).unwrap()).is_err(), "{text}");
        }
    }
}
