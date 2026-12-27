//! Asks the Rust SDK what the conformance suite asks: the protocol of
//! `tools/python/sdk_tools/driver.py`, over `llmlint::history` itself.

use std::io::{stdin, BufRead};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use clap::ValueEnum;
use llmlint::discovery::DiscoveryPlugin;
use llmlint::domain::labels;
use llmlint::history::documents::Outcome;
use llmlint::history::query::{
    Filters, Page, PruneQuery, PruneRuns, RuleQuery, RulesQuery, RunsQuery,
};
use llmlint::history::History;
use serde::Deserialize;
use serde_json::{json, Value};

type Failed = Box<dyn std::error::Error>;

#[derive(Deserialize)]
struct Asked {
    function: String,
    operands: Vec<Value>,
    options: Options,
}

/// One value or several.
#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMore {
    One(String),
    More(Vec<String>),
}

/// Every option of every question. A name that is none is refused.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Options {
    cwd: Option<PathBuf>,
    dir: Option<PathBuf>,
    config: Option<OneOrMore>,
    discovery: Option<Vec<DiscoveryPlugin>>,
    refresh: bool,
    discovered_by: Option<String>,
    repository: Option<OneOrMore>,
    label: Option<OneOrMore>,
    session: Option<String>,
    search: Option<String>,
    since: Option<String>,
    until: Option<String>,
    source: Option<OneOrMore>,
    rule: Option<OneOrMore>,
    outcome: Option<OneOrMore>,
    cursor: Option<String>,
    limit: Option<usize>,
    sort: Option<String>,
    before: Option<String>,
    keep: Option<usize>,
    run: Option<OneOrMore>,
    yes: bool,
}

fn texts(value: &Option<OneOrMore>) -> &[String] {
    match value {
        None => &[],
        Some(OneOrMore::One(one)) => std::slice::from_ref(one),
        Some(OneOrMore::More(more)) => more,
    }
}

fn all<T>(texts: &[String], read: impl Fn(&str) -> Result<T, Failed>) -> Result<Vec<T>, Failed> {
    texts.iter().map(|text| read(text)).collect()
}

fn held<T: TryFrom<String, Error = String>>(text: &str) -> Result<T, Failed> {
    Ok(T::try_from(text.to_string())?)
}

fn parsed<T: FromStr>(text: &str) -> Result<T, Failed>
where
    T::Err: Into<Failed>,
{
    text.parse().map_err(Into::into)
}

fn sorted<T: ValueEnum + Default>(sort: &Option<String>) -> Result<T, Failed> {
    let sort = sort.as_ref().map(|name| T::from_str(name, false));
    Ok(sort.transpose()?.unwrap_or_default())
}

impl Options {
    fn history(&self) -> Result<History, Failed> {
        let cwd = self.cwd.clone().map_or_else(std::env::current_dir, Ok)?;
        let history = History::discover(&cwd, self.dir.clone())?;
        Ok(match &self.discovery {
            Some(plugins) => history.with_discovery(plugins.clone()),
            None => history,
        })
    }

    fn filters(&self) -> Result<Filters, Failed> {
        Ok(Filters {
            repositories: all(texts(&self.repository), held)?,
            sources: all(texts(&self.source), held)?,
            rules: all(texts(&self.rule), parsed)?,
            outcomes: all(texts(&self.outcome), |text| {
                Ok(serde_json::from_value::<Outcome>(json!(text))?)
            })?,
            labels: all(texts(&self.label), |text| {
                Ok(labels::parse_entry(text, "label")?)
            })?,
            session: self.session.as_deref().map(held).transpose()?,
            search: self.search.clone(),
            since: self.since.as_deref().map(parsed).transpose()?,
            until: self.until.as_deref().map(parsed).transpose()?,
            discovered_by: self.discovered_by.as_deref().map(held).transpose()?,
        })
    }

    fn page(&self) -> Result<Page, Failed> {
        Ok(Page {
            cursor: self.cursor.as_deref().map(held).transpose()?,
            limit: self.limit.map(TryInto::try_into).transpose()?,
        })
    }

    fn prune(&self) -> Result<PruneQuery, Failed> {
        Ok(PruneQuery {
            runs: match (&self.before, self.keep) {
                (Some(moment), _) => PruneRuns::Before(parsed(moment)?),
                (None, Some(count)) => PruneRuns::KeepNewest(count),
                (None, None) => PruneRuns::Named(all(texts(&self.run), held)?),
            },
            repository: texts(&self.repository)
                .first()
                .map(|id| held(id))
                .transpose()?,
            mode: self.yes.into(),
        })
    }
}

fn answer(asked: &Asked) -> Result<Value, Failed> {
    let options = &asked.options;
    let operand = |at: usize| {
        asked
            .operands
            .get(at)
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    let history = options.history()?;
    if asked.function == "rule_set" {
        let configs: Vec<PathBuf> = texts(&options.config).iter().map(PathBuf::from).collect();
        let cwd = options.cwd.as_deref().unwrap_or(Path::new("."));
        return Ok(json!(history.rule_set(cwd, &configs)?.document));
    }
    let filters = options.filters()?;
    if asked.function == "history_refresh" {
        return Ok(json!(history.refresh(filters.discovered_by.as_ref())?));
    }
    if options.refresh {
        history.refresh(filters.discovered_by.as_ref())?;
    }
    Ok(match asked.function.as_str() {
        "history_overview" => json!(history.overview(&filters)?),
        "history_runs" => {
            let (sort, page) = (sorted(&options.sort)?, options.page()?);
            json!(
                history
                    .runs(&RunsQuery {
                        filters,
                        sort,
                        page
                    })?
                    .document
            )
        }
        "history_run" => json!(history.run(&parsed(operand(0))?)?.document),
        "history_diff" => json!(history.diff(&parsed(operand(0))?)?.document),
        "history_conversation" => {
            let index = asked.operands.get(1).and_then(Value::as_u64);
            let index = index.ok_or("no index was given")?.try_into()?;
            json!(history.conversation(&parsed(operand(0))?, index)?)
        }
        "history_rules" => {
            let (sort, page) = (sorted(&options.sort)?, options.page()?);
            json!(
                history
                    .rules(&RulesQuery {
                        filters,
                        sort,
                        page
                    })?
                    .document
            )
        }
        "history_rule" => {
            let rule = parsed(operand(0))?;
            let (sort, page) = (sorted(&options.sort)?, options.page()?);
            let query = RuleQuery {
                rule,
                filters,
                sort,
                page,
            };
            json!(history.rule(&query)?.document)
        }
        "history_usage" => json!(history.usage()?),
        "history_prune" => json!(history.prune(&options.prune()?)?),
        other => return Err(format!("no function is named {other}").into()),
    })
}

fn main() -> Result<(), Failed> {
    for line in stdin().lock().lines() {
        let said = serde_json::from_str(&line?).map_err(Failed::from);
        let said = match said.and_then(|asked| answer(&asked)) {
            Ok(document) => json!({"document": document}),
            Err(why) => match why.downcast_ref::<llmlint::errors::Error>() {
                Some(refused) => {
                    json!({"refused": refused.to_string(), "exit_code": refused.exit_code()})
                }
                None => json!({"failed": why.to_string()}),
            },
        };
        println!("{said}");
    }
    Ok(())
}
