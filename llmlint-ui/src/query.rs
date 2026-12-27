//! Reading a route's parameters into the questions llmlint's command line asks: each
//! filter under its command-line name, with `_` for `-`, and repeated where the command
//! repeats it.

use std::num::NonZeroUsize;
use std::str::FromStr;

use clap::ValueEnum;
use llmlint::domain::labels;
use llmlint::history::documents::{Directory, Outcome, PruneMode, RepositoryId};
use llmlint::history::query::{
    EvaluationSort, Filters, Moment, Page, PruneQuery, PruneRuns, RuleQuery, RulesQuery,
    RunSelector, RunsQuery,
};
use serde::Deserialize;

use crate::error::{ApiError, ErrorCode};

type Read<T> = Result<T, ApiError>;

/// The parameters of one request, each taken once by what reads it.
pub(crate) struct Parameters(Vec<(String, String)>);

impl Parameters {
    pub fn of(query: Option<&str>) -> Self {
        let pairs = form_urlencoded::parse(query.unwrap_or_default().as_bytes());
        Parameters(
            pairs
                .map(|(name, value)| (name.into_owned(), value.into_owned()))
                .collect(),
        )
    }

    /// Every value of `name`, in order.
    pub fn all(&mut self, name: &str) -> Vec<String> {
        let mut taken = Vec::new();
        self.0.retain(|(given, value)| {
            if given == name {
                taken.push(value.clone());
            }
            given != name
        });
        taken
    }

    pub fn one(&mut self, name: &str) -> Read<Option<String>> {
        let mut values = self.all(name);
        match values.len() {
            0 | 1 => Ok(values.pop()),
            _ => Err(ApiError::query(name, "give it once")),
        }
    }

    pub fn needed(&mut self, name: &str) -> Read<String> {
        self.one(name)?
            .ok_or_else(|| ApiError::query(name, "it is needed"))
    }

    fn read<T, E: std::fmt::Display>(
        &mut self,
        name: &str,
        read: impl Fn(String) -> Result<T, E>,
    ) -> Read<Option<T>> {
        let value = self.one(name)?;
        let value = value.map(read).transpose();
        value.map_err(|why| ApiError::query(name, why))
    }

    fn each<T, E: std::fmt::Display>(
        &mut self,
        name: &str,
        read: impl Fn(String) -> Result<T, E>,
    ) -> Read<Vec<T>> {
        let values = self.all(name).into_iter().map(read);
        let values: Result<_, _> = values.collect();
        values.map_err(|why| ApiError::query(name, why))
    }

    /// Refuse whatever nothing took.
    pub fn done(self) -> Read<()> {
        match self.0.first() {
            None => Ok(()),
            Some((name, _)) => Err(ApiError::new(
                ErrorCode::BadQuery,
                format!("{name} is no filter of this route"),
            )),
        }
    }
}

fn parsed<T: FromStr<Err = String>>(text: String) -> Result<T, String> {
    text.parse()
}

fn choice<T: ValueEnum + Default>(text: String) -> Result<T, String> {
    T::from_str(&text, false)
}

fn outcome(text: String) -> Result<Outcome, String> {
    serde_json::from_value(text.replace('-', "_").into())
        .map_err(|_| "expected pass, fail, not_relevant, skipped, ignored or errored".to_string())
}

fn filters(from: &mut Parameters) -> Read<Filters> {
    Ok(Filters {
        repositories: from.each("repository", RepositoryId::try_from)?,
        sources: from.each("source", TryFrom::try_from)?,
        rules: from.each("rule", parsed)?,
        outcomes: from.each("outcome", outcome)?,
        labels: labels::parse_flags(&from.all("label"))
            .map_err(|why| ApiError::query("label", why))?,
        session: from.read("session", TryFrom::try_from)?,
        search: from.one("search")?.filter(|text| !text.is_empty()),
        since: from.read("since", parsed::<Moment>)?,
        until: from.read("until", parsed::<Moment>)?,
        discovered_by: from.read("discovered_by", TryFrom::try_from)?,
    })
}

fn page(from: &mut Parameters) -> Read<Page> {
    let limit = |text: String| {
        text.parse::<NonZeroUsize>()
            .map_err(|_| format!("{text:?} is no number of rows"))
    };
    let page = Page {
        cursor: from.read("cursor", TryFrom::try_from).map_err(cursor)?,
        limit: from.read("limit", limit)?,
    };
    check(&page)?;
    Ok(page)
}

fn cursor(error: impl std::fmt::Display) -> ApiError {
    ApiError::new(ErrorCode::BadCursor, error.to_string())
}

/// Refuse a cursor that no list gave.
pub(crate) fn check(page: &Page) -> Read<()> {
    page.check().map_err(cursor)
}

pub(crate) fn overview(mut from: Parameters) -> Read<Filters> {
    let filters = filters(&mut from)?;
    from.done()?;
    Ok(filters)
}

pub(crate) fn runs(mut from: Parameters) -> Read<RunsQuery> {
    let query = RunsQuery {
        filters: filters(&mut from)?,
        sort: from.read("sort", choice)?.unwrap_or_default(),
        page: page(&mut from)?,
    };
    from.done()?;
    Ok(query)
}

pub(crate) fn rules(mut from: Parameters) -> Read<RulesQuery> {
    let query = RulesQuery {
        filters: filters(&mut from)?,
        sort: from.read("sort", choice)?.unwrap_or_default(),
        page: page(&mut from)?,
    };
    from.done()?;
    Ok(query)
}

pub(crate) fn rule(mut from: Parameters) -> Read<RuleQuery> {
    let id = from.needed("id")?;
    // `llmlint history rule` takes one rule and the file declaring it with it.
    for name in ["rule", "source"] {
        if from.one(name)?.is_some() {
            return Err(ApiError::query(name, "this route takes one rule, by `id`"));
        }
    }
    let query = RuleQuery {
        rule: parsed(id).map_err(|why| ApiError::query("id", why))?,
        filters: filters(&mut from)?,
        sort: from
            .read("sort", choice::<EvaluationSort>)?
            .unwrap_or_default(),
        page: page(&mut from)?,
    };
    from.done()?;
    Ok(query)
}

/// One run, under the name `name`.
pub(crate) fn run(mut from: Parameters, name: &str) -> Read<RunSelector> {
    let run = selector(&mut from, name)?;
    from.done()?;
    Ok(run)
}

pub(crate) fn conversation(mut from: Parameters) -> Read<(RunSelector, u32)> {
    let run = selector(&mut from, "run")?;
    let index = index(&mut from)?;
    from.done()?;
    Ok((run, index))
}

fn selector(from: &mut Parameters, name: &str) -> Read<RunSelector> {
    let run = from.needed(name)?;
    parsed(run).map_err(|why| ApiError::query(name, why))
}

pub(crate) fn index(from: &mut Parameters) -> Read<u32> {
    let index = from.needed("index")?;
    let index = index
        .parse()
        .map_err(|_| format!("{index:?} is no conversation's number, which start at 0"));
    index.map_err(|why| ApiError::query("index", why))
}

/// What to remove of one tool's own history, and whether to: both prune routes' question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    pub what: Removed,
    /// Only this repository's.
    pub repository: Option<OfRepository>,
    /// Without [`PruneMode::Applied`] they are only counted.
    pub mode: PruneMode,
}

/// A repository by its hosted name, or by its directory where it has none, which only
/// llmlint-test tells suite runs apart by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfRepository {
    /// `host/owner/name`.
    Hosted(RepositoryId),
    Local(Directory),
}

impl FromStr for OfRepository {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let directory = Directory::try_from(text.to_string()).map(OfRepository::Local);
        directory.or_else(|_| RepositoryId::try_from(text.to_string()).map(OfRepository::Hosted))
    }
}

impl std::fmt::Display for OfRepository {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            OfRepository::Hosted(id) => id.as_str(),
            OfRepository::Local(directory) => directory.as_str(),
        })
    }
}

/// Which runs a [`Removal`] takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removed {
    /// Everything before this day or UTC moment.
    Before(Moment),
    /// All but the newest this many of each repository.
    AllButNewest(usize),
}

impl Removal {
    /// The removal a request's body asks for.
    pub(crate) fn read(body: &[u8]) -> Read<Removal> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Body {
            before: Option<String>,
            keep: Option<usize>,
            repository: Option<String>,
            apply: bool,
        }
        let body: Body = serde_json::from_slice(body)
            .map_err(|why| ApiError::new(ErrorCode::BadQuery, format!("the body: {why}")))?;
        let what = match (body.before, body.keep) {
            (Some(before), None) => {
                Removed::Before(parsed(before).map_err(|why| ApiError::query("before", why))?)
            }
            (None, Some(count)) => Removed::AllButNewest(count),
            _ => {
                return Err(ApiError::new(
                    ErrorCode::BadQuery,
                    "give either `before`, a day or UTC moment, or `keep`, how many of the \
                     newest to keep",
                ))
            }
        };
        let repository = body.repository.map(parsed).transpose();
        Ok(Removal {
            what,
            repository: repository.map_err(|why| ApiError::query("repository", why))?,
            mode: PruneMode::from(body.apply),
        })
    }

    /// The question llmlint's own prune asks.
    pub(crate) fn of_runs(self) -> Read<PruneQuery> {
        let repository = match self.repository {
            None => None,
            Some(OfRepository::Hosted(id)) => Some(id),
            Some(OfRepository::Local(_)) => {
                let why = "llmlint's own runs are removed by a hosted repository, host/owner/name";
                return Err(ApiError::query("repository", why));
            }
        };
        Ok(PruneQuery {
            runs: match self.what {
                Removed::Before(at) => PruneRuns::Before(at),
                Removed::AllButNewest(count) => PruneRuns::KeepNewest(count),
            },
            repository,
            mode: self.mode,
        })
    }
}
