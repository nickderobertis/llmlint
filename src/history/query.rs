//! What a question about history narrows its answer to: the same filters the
//! command line takes, as typed values. Pure.

use std::num::NonZeroUsize;
use std::str::FromStr;

use clap::ValueEnum;

use super::documents::{
    DiscoveredBy, Outcome, PageCursor, RepositoryId, RuleId, RunId, SessionId, SourceId, Timestamp,
};
use crate::domain::config::is_valid_rule_name;
use crate::domain::labels::Label;
use crate::domain::rule_listing::RuleName;
use crate::errors::{Error, Result};

/// The days counts and runs cover when a question names no dates.
pub const DEFAULT_DAYS: u64 = 90;

/// The rows a page holds when a question does not say.
pub const DEFAULT_LIMIT: usize = 100;

/// A day (`2026-07-05`) or a moment (`2026-07-05T14:22:10Z`), in UTC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moment {
    /// A whole day: its first second, held as a moment.
    Day(Timestamp),
    Instant(Timestamp),
}

impl Moment {
    /// The first second of it.
    pub fn start(&self) -> &Timestamp {
        match self {
            Moment::Day(at) | Moment::Instant(at) => at,
        }
    }

    /// The last second of it.
    pub fn end(&self) -> Timestamp {
        match self {
            Moment::Day(at) => {
                let last = at.as_str().replace("T00:00:00Z", "T23:59:59Z");
                Timestamp::try_from(last).unwrap_or_else(|_| at.clone())
            }
            Moment::Instant(at) => at.clone(),
        }
    }

    /// Whether `timestamp` is in it or earlier, a day's last second counting whole.
    fn reaches(&self, timestamp: &Timestamp) -> bool {
        match self {
            Moment::Day(_) => date(timestamp) <= date(self.start()),
            Moment::Instant(at) => timestamp <= at,
        }
    }

    /// The text it is read from.
    fn as_str(&self) -> &str {
        match self {
            Moment::Day(at) => date(at),
            Moment::Instant(at) => at.as_str(),
        }
    }
}

/// The day a moment is in, `2026-07-05`.
fn date(at: &Timestamp) -> &str {
    at.as_str().split('T').next().unwrap_or_default()
}

impl FromStr for Moment {
    type Err = String;

    fn from_str(text: &str) -> std::result::Result<Self, String> {
        if let Ok(day) = Timestamp::try_from(format!("{text}T00:00:00Z")) {
            return Ok(Moment::Day(day));
        }
        Timestamp::try_from(text.to_string())
            .map(Moment::Instant)
            .map_err(|_| {
                format!(
                    "{text:?} is no date: give a day (2026-07-05) or a UTC moment \
                     (2026-07-05T14:22:10Z)"
                )
            })
    }
}

/// A rule, by its id or by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleSelector {
    Id(RuleId),
    /// Every rule of this name.
    Name(RuleName),
}

impl RuleSelector {
    pub fn selects(&self, id: &RuleId) -> bool {
        match self {
            RuleSelector::Id(asked) => asked == id,
            RuleSelector::Name(name) => name.0 == id.name(),
        }
    }
}

impl FromStr for RuleSelector {
    type Err = String;

    fn from_str(text: &str) -> std::result::Result<Self, String> {
        if text.contains('#') {
            return RuleId::try_from(text.to_string()).map(RuleSelector::Id);
        }
        if is_valid_rule_name(text) {
            return Ok(RuleSelector::Name(RuleName(text.to_string())));
        }
        Err(format!(
            "{text:?} is neither a rule's name (letters, digits and underscores) nor its id \
             (<source id>#<name>)"
        ))
    }
}

impl std::fmt::Display for RuleSelector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RuleSelector::Id(id) => f.write_str(id.as_str()),
            RuleSelector::Name(name) => write!(f, "{name}"),
        }
    }
}

/// A run, by its id or as the most recent one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunSelector {
    /// Spelled `latest`.
    Latest,
    Id(RunId),
}

impl FromStr for RunSelector {
    type Err = String;

    fn from_str(text: &str) -> std::result::Result<Self, String> {
        match text {
            "latest" => Ok(RunSelector::Latest),
            id => RunId::try_from(id.to_string()).map(RunSelector::Id),
        }
    }
}

impl From<RunId> for RunSelector {
    fn from(id: RunId) -> Self {
        RunSelector::Id(id)
    }
}

impl std::fmt::Display for RunSelector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RunSelector::Latest => "latest",
            RunSelector::Id(id) => id.as_str(),
        })
    }
}

/// What to narrow an answer to. An empty filter narrows nothing; several values
/// of one keep what matches any of them, except `labels`, which must all match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filters {
    pub repositories: Vec<RepositoryId>,
    /// Rules declared by one of these files.
    pub sources: Vec<SourceId>,
    pub rules: Vec<RuleSelector>,
    pub outcomes: Vec<Outcome>,
    /// Labels of the run, or of the harness's own history of it.
    pub labels: Vec<Label>,
    /// A session that judged in the run, or one of its records.
    pub session: Option<SessionId>,
    /// Text to find, in any letter case.
    pub search: Option<String>,
    /// With neither this nor `until`, the last [`DEFAULT_DAYS`] days.
    pub since: Option<Moment>,
    pub until: Option<Moment>,
    /// Only what came through this: this machine's own history, or one discovery
    /// plugin.
    pub discovered_by: Option<DiscoveredBy>,
}

/// Which page to give.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    /// The `next_cursor` of the page before.
    pub cursor: Option<PageCursor>,
    /// How many rows, [`DEFAULT_LIMIT`] when unset.
    pub limit: Option<NonZeroUsize>,
}

impl Page {
    /// Refuse a cursor that no list gave, before anything is asked with it.
    pub fn check(&self) -> Result<()> {
        self.cursor.as_ref().map(Cursor::decode).transpose()?;
        Ok(())
    }

    pub(crate) fn limit(&self) -> usize {
        self.limit.map_or(DEFAULT_LIMIT, NonZeroUsize::get)
    }
}

/// The order of a list of runs.
#[derive(ValueEnum, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RunSort {
    /// The latest first.
    #[default]
    Newest,
    /// The earliest first.
    Oldest,
    /// The runs with the most failed rules first.
    Failed,
}

/// The order of a list of rules.
#[derive(ValueEnum, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RuleSort {
    /// The most recently evaluated first.
    #[default]
    Newest,
    /// By name.
    Name,
    /// The most often failed first.
    Failed,
    /// The most often evaluated first.
    Evaluated,
}

/// The order of one rule's evaluations.
#[derive(ValueEnum, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EvaluationSort {
    /// The latest first.
    #[default]
    Newest,
    /// The earliest first.
    Oldest,
}

/// Which runs to list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunsQuery {
    pub filters: Filters,
    pub sort: RunSort,
    pub page: Page,
}

/// Which rules to list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RulesQuery {
    pub filters: Filters,
    pub sort: RuleSort,
    pub page: Page,
}

/// Which of one rule's evaluations to give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleQuery {
    /// The rule, by name only where one rule has that name.
    pub rule: RuleSelector,
    pub filters: Filters,
    pub sort: EvaluationSort,
    pub page: Page,
}

/// Which runs a prune removes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PruneRuns {
    /// Those before a moment.
    Before(Moment),
    /// All but the newest this many of each repository.
    KeepNewest(usize),
    /// These, one that is not there counting as already removed.
    Named(Vec<RunId>),
}

/// What to prune, and whether to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PruneQuery {
    pub runs: PruneRuns,
    /// Only this repository's runs.
    pub repository: Option<RepositoryId>,
    pub mode: super::documents::PruneMode,
}

/// From when and until when an answer covers, either open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Window {
    pub since: Option<Timestamp>,
    pub until: Option<Moment>,
}

impl Window {
    pub fn covers(&self, timestamp: &Timestamp) -> bool {
        self.since.as_ref().is_none_or(|since| timestamp >= since)
            && self
                .until
                .as_ref()
                .is_none_or(|until| until.reaches(timestamp))
    }
}

/// Where a row stands in its list's order, ascending: a rank, a moment and an id,
/// which together are unlike any other row's.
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
        PageCursor::try_from(text).map_err(Error::History)
    }

    pub fn decode(cursor: &PageCursor) -> Result<Cursor> {
        let refused = || {
            Error::History(format!(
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
    fn a_day_covers_all_of_itself() {
        let day: Moment = "2026-07-05".parse().unwrap();
        assert_eq!(day.start().as_str(), "2026-07-05T00:00:00Z");
        assert_eq!(day.end().as_str(), "2026-07-05T23:59:59Z");
        let instant: Moment = "2026-07-05T14:22:10Z".parse().unwrap();
        assert_eq!(instant.start(), &instant.end());
        let covers = |until: &str, at: &str| {
            let window = Window {
                since: None,
                until: Some(until.parse().unwrap()),
            };
            window.covers(&at.to_string().try_into().unwrap())
        };
        assert!(covers("2026-07-05", "2026-07-05T23:59:59.9Z"));
        assert!(!covers("2026-07-05", "2026-07-06T00:00:00Z"));
        assert!(covers("2026-07-05T14:22:10.5Z", "2026-07-05T14:22:10Z"));
        assert!(!covers("2026-07-05T14:22:10Z", "2026-07-05T14:22:10.5Z"));
        for text in ["", "yesterday", "2026-02-30", "2026-07-05T14:22:10+01:00"] {
            assert!(text.parse::<Moment>().is_err(), "{text}");
        }
    }

    #[test]
    fn a_cursor_reads_back_whole_and_a_made_up_one_is_refused() {
        let cursor = Cursor {
            window: Window {
                since: Some("2026-07-05T00:00:00Z".to_string().try_into().unwrap()),
                until: None,
            },
            last: SortKey {
                rank: -3,
                moment: "2026-07-05T14:22:10Z".into(),
                id: "a~b".into(),
            },
        };
        assert_eq!(Cursor::decode(&cursor.encode().unwrap()).unwrap(), cursor);
        for text in ["nope", "x~~0~a~b", "~~many~a~b"] {
            let cursor = PageCursor::try_from(text.to_string()).unwrap();
            assert!(Cursor::decode(&cursor).is_err(), "{text}");
            let page = Page {
                cursor: Some(cursor),
                limit: None,
            };
            assert!(page.check().is_err(), "{text}");
        }
    }

    #[test]
    fn a_rule_is_found_by_its_id_or_its_name() {
        let text = "github.example.com/acme/shared-rules/a.yml#one";
        let id = RuleId::try_from(text.to_string()).unwrap();
        let selects = |text: &str| text.parse::<RuleSelector>().unwrap().selects(&id);
        assert!(selects("one"));
        assert!(selects(text));
        assert!(!selects("#one"));
        assert!(!selects("two"));
        for no_rule in ["", "two words", "a#b c"] {
            assert!(no_rule.parse::<RuleSelector>().is_err(), "{no_rule:?}");
        }
    }
}
