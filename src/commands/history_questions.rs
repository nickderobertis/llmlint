//! `llmlint history <question>`: ask one, and print its document or its text.

use serde::Serialize;

use crate::cli::{
    AskArgs, EvaluationFilterArgs, HistoryQuestion, OutputFormat, PageArgs, PruneArgs,
    RunFilterArgs,
};
use crate::commands::{history_text, lint};
use crate::domain::labels;
use crate::errors::{Error, Result};
use crate::history::documents::PruneMode;
use crate::history::query::{
    Filters, Page, PruneQuery, PruneRuns, RuleQuery, RuleSelector, RulesQuery, RunsQuery,
};
use crate::history::History;
use crate::io::terminal;

pub fn run(question: HistoryQuestion) -> Result<i32> {
    match question {
        HistoryQuestion::Overview(args) => {
            let filters = filters(args.runs, args.evaluations)?;
            let overview = open(&args.ask)?.overview(&filters)?;
            print(&args.ask, &overview, || history_text::overview(&overview))
        }
        HistoryQuestion::Runs(args) => {
            let query = RunsQuery {
                filters: filters(args.runs, args.evaluations)?,
                sort: args.sort,
                page: page(args.page),
            };
            let runs = open(&args.ask)?.runs(&query)?;
            print(&args.ask, &runs.document, || history_text::runs(&runs))
        }
        HistoryQuestion::Run(args) => {
            let run = open(&args.ask)?.run(&args.id)?;
            print(&args.ask, &run.document, || history_text::run(&run))
        }
        HistoryQuestion::Diff(args) => {
            let diff = open(&args.ask)?.diff(&args.id)?;
            print(&args.ask, &diff.document, || history_text::diff(&diff))
        }
        HistoryQuestion::Conversation(args) => {
            let history = open(&args.ask)?;
            match args.ask.format {
                OutputFormat::Json => {
                    let conversation = history.conversation(&args.id, args.index)?;
                    print(&args.ask, &conversation, String::new)
                }
                OutputFormat::Human => {
                    match history.conversation_text(&args.id, args.index)? {
                        Ok(text) => print!("{text}"),
                        Err(why) => println!("{}", history_text::no_transcript(why)),
                    }
                    Ok(0)
                }
            }
        }
        HistoryQuestion::Rules(args) => {
            let query = RulesQuery {
                filters: filters(args.runs, args.evaluations)?,
                sort: args.sort,
                page: page(args.page),
            };
            let rules = open(&args.ask)?.rules(&query)?;
            print(&args.ask, &rules.document, || history_text::rules(&rules))
        }
        HistoryQuestion::Rule(args) => {
            let evaluations = EvaluationFilterArgs {
                outcome: args.outcome,
                ..EvaluationFilterArgs::default()
            };
            let query = RuleQuery {
                rule: RuleSelector::new(args.rule),
                filters: filters(args.runs, evaluations)?,
                sort: args.sort,
                page: page(args.page),
            };
            let (rule, outcomes) = open(&args.ask)?.rule_with_outcomes(&query)?;
            print(&args.ask, &rule.document, || {
                history_text::rule(&rule, &outcomes, &query.filters, terminal::width())
            })
        }
        HistoryQuestion::Usage(ask) => {
            let usage = open(&ask)?.usage()?;
            print(&ask, &usage, || history_text::usage(&usage))
        }
        HistoryQuestion::Prune(args) => prune(args),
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
        mode: match args.yes {
            true => PruneMode::Applied,
            false => PruneMode::Counted,
        },
    };
    let pruned = open(&args.ask)?.prune(&query)?;
    print(&args.ask, &pruned, || history_text::prune(&pruned, &query))
}

fn open(ask: &AskArgs) -> Result<History> {
    History::discover(&lint::resolve_cwd(&ask.cwd)?, ask.dir.clone())
}

/// Print `document`, or what `text` makes of it for a person.
fn print(ask: &AskArgs, document: &impl Serialize, text: impl FnOnce() -> String) -> Result<i32> {
    match ask.format {
        OutputFormat::Json => println!(
            "{}",
            serde_json::to_string_pretty(document).map_err(|e| Error::Io(e.to_string()))?
        ),
        OutputFormat::Human => print!("{}", text()),
    }
    Ok(0)
}

fn filters(runs: RunFilterArgs, evaluations: EvaluationFilterArgs) -> Result<Filters> {
    Ok(Filters {
        repositories: runs.repository,
        sources: evaluations.source,
        rules: evaluations
            .rule
            .into_iter()
            .map(RuleSelector::new)
            .collect(),
        outcomes: evaluations.outcome,
        labels: labels::parse_flags(&runs.label)?,
        session: runs.session,
        search: runs.search.filter(|text| !text.is_empty()),
        since: runs.since,
        until: runs.until,
    })
}

fn page(args: PageArgs) -> Page {
    Page {
        cursor: args.cursor,
        limit: args.limit,
    }
}
