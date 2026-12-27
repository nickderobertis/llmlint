//! `llmlint history <question>`: ask one, and print its document or its text.

use serde::Serialize;

use crate::cli::{
    AskArgs, EvaluationFilterArgs, HistoryQuestion, OutputFormat, PageArgs, PruneArgs,
    RunFilterArgs,
};
use crate::commands::{history_text, lint};
use crate::discovery::PluginName;
use crate::errors::{Error, Result};
use crate::history::documents::{DiscoveredBy, Discovery};
use crate::history::query::{
    Filters, Page, PruneQuery, PruneRuns, RuleQuery, RulesQuery, RunsQuery,
};
use crate::history::History;
use crate::io::discovery::end_with_this_process;
use crate::io::terminal;

pub fn run(question: HistoryQuestion) -> Result<i32> {
    match question {
        HistoryQuestion::Overview(args) => {
            let filters = filters(args.runs, args.evaluations);
            let history = open(&args.ask, filters.discovered_by.as_ref())?;
            let overview = history.overview(&filters)?;
            print(&args.ask, &overview, || {
                over_all(&history, history_text::overview(&overview))
            })
        }
        HistoryQuestion::Runs(args) => {
            let query = RunsQuery {
                filters: filters(args.runs, args.evaluations),
                sort: args.sort,
                page: page(args.page),
            };
            let history = open(&args.ask, query.filters.discovered_by.as_ref())?;
            let runs = history.runs(&query)?;
            print(&args.ask, &runs.document, || {
                over_all(&history, history_text::runs(&runs))
            })
        }
        HistoryQuestion::Run(args) => {
            let history = open(&args.ask, None)?;
            let run = history.run(&args.id)?;
            print(&args.ask, &run.document, || {
                over_all(&history, history_text::run(&run))
            })
        }
        HistoryQuestion::Diff(args) => {
            let history = open(&args.ask, None)?;
            let diff = history.diff(&args.id)?;
            print(&args.ask, &diff.document, || {
                shown(&history, history_text::diff(&diff))
            })
        }
        HistoryQuestion::Conversation(args) => {
            let history = open(&args.ask, None)?;
            match args.ask.format {
                OutputFormat::Json => {
                    let conversation = history.conversation(&args.id, args.index)?;
                    print(&args.ask, &conversation, || Ok(String::new()))
                }
                OutputFormat::Human => {
                    match history.conversation_text(&args.id, args.index)? {
                        Ok(text) => print!("{}", shown(&history, text)?),
                        Err(why) => println!("{}", history_text::no_transcript(why)),
                    }
                    Ok(0)
                }
            }
        }
        HistoryQuestion::Rules(args) => {
            let query = RulesQuery {
                filters: filters(args.runs, args.evaluations),
                sort: args.sort,
                page: page(args.page),
            };
            let history = open(&args.ask, query.filters.discovered_by.as_ref())?;
            let rules = history.rules(&query)?;
            print(&args.ask, &rules.document, || {
                over_all(&history, history_text::rules(&rules))
            })
        }
        HistoryQuestion::Rule(args) => {
            let evaluations = EvaluationFilterArgs {
                outcome: args.outcome,
                ..EvaluationFilterArgs::default()
            };
            let query = RuleQuery {
                rule: args.rule,
                filters: filters(args.runs, evaluations),
                sort: args.sort,
                page: page(args.page),
            };
            let history = open(&args.ask, query.filters.discovered_by.as_ref())?;
            let (rule, outcomes) = history.rule_with_outcomes(&query)?;
            print(&args.ask, &rule.document, || {
                let width = terminal::width();
                let text = history_text::rule(&rule, &outcomes, &query.filters, width);
                over_all(&history, text)
            })
        }
        HistoryQuestion::Usage(ask) => {
            let history = open(&ask, None)?;
            let usage = history.usage()?;
            print(&ask, &usage, || {
                over_all(&history, history_text::usage(&usage))
            })
        }
        HistoryQuestion::Prune(args) => prune(args),
        HistoryQuestion::Refresh(args) => {
            let history = open(
                &AskArgs {
                    // Else every plugin is asked twice: here, and for the answer below.
                    refresh: false,
                    ..args.ask.clone()
                },
                None,
            )?;
            let refresh = history.refresh(args.only.discovered_by.as_ref())?;
            print(&args.ask, &refresh, || {
                shown(&history, standing(&history, &refresh.discovery)?)
            })
        }
    }
}

fn prune(args: PruneArgs) -> Result<i32> {
    let runs = match (args.before, args.keep) {
        (Some(moment), _) => PruneRuns::Before(moment),
        (None, Some(count)) => PruneRuns::KeepNewest(count),
        (None, None) => PruneRuns::Named(args.run),
    };
    let query = PruneQuery {
        runs,
        repository: args.repository,
        mode: args.yes,
    };
    let pruned = open(&args.ask, None)?.prune(&query)?;
    print(&args.ask, &pruned, || {
        Ok(history_text::prune(&pruned, &query))
    })
}

/// The history `ask` is about, refreshed first where it says so: of `only` one
/// source where the question keeps to that.
fn open(ask: &AskArgs, only: Option<&DiscoveredBy>) -> Result<History> {
    let mut history = History::discover(&lint::resolve_cwd(&ask.cwd)?, ask.dir.clone())?;
    if let Some(plugins) = ask.discovery.given()? {
        history = history.with_discovery(plugins);
    }
    if has_plugins(&history.discovery()?) {
        end_with_this_process();
    }
    if ask.refresh {
        history.refresh(only)?;
    }
    Ok(history)
}

/// Whether anything but this machine's own history is among `discovery`.
fn has_plugins(discovery: &[Discovery]) -> bool {
    discovery.len() > 1
}

/// `text`, and below it where each discovery plugin stands.
fn over_all(history: &History, text: String) -> Result<String> {
    let standing = standing(history, &history.discovery()?)?;
    shown(history, text + &standing)
}

/// `text` for a terminal. What a discovery plugin wrote, or its entry holds, must not
/// steer it, so no control character but a line's end or a tab is left where one is
/// registered.
fn shown(history: &History, text: String) -> Result<String> {
    if !has_plugins(&history.discovery()?) {
        return Ok(text);
    }
    let plain = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    Ok(text.chars().filter(plain).collect())
}

/// Where each discovery plugin among `discovery` stands, or nothing where there is
/// none.
fn standing(history: &History, discovery: &[Discovery]) -> Result<String> {
    let mut plugins = Vec::new();
    for one in discovery {
        if let Ok(name) = PluginName::try_from(one.name.as_str().to_string()) {
            plugins.push((one, history.answered_version(&name)?));
        }
    }
    Ok(history_text::standing(&plugins))
}

/// Print `document`, or what `text` makes of it for a person.
fn print(
    ask: &AskArgs,
    document: &impl Serialize,
    text: impl FnOnce() -> Result<String>,
) -> Result<i32> {
    match ask.format {
        OutputFormat::Json => println!(
            "{}",
            serde_json::to_string_pretty(document).map_err(|e| Error::Io(e.to_string()))?
        ),
        OutputFormat::Human => print!("{}", text()?),
    }
    Ok(0)
}

fn filters(runs: RunFilterArgs, evaluations: EvaluationFilterArgs) -> Filters {
    Filters {
        repositories: runs.repository,
        sources: evaluations.source,
        rules: evaluations.rule,
        outcomes: evaluations.outcome,
        labels: runs.label,
        session: runs.session,
        search: runs.search.filter(|text| !text.is_empty()),
        since: runs.since,
        until: runs.until,
        discovered_by: runs.only.discovered_by,
    }
}

fn page(args: PageArgs) -> Page {
    Page {
        cursor: args.cursor,
        limit: args.limit,
    }
}
