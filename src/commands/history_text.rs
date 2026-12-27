//! What the answers about history look like to a person. Pure: each function
//! turns one document into text.

use std::collections::HashMap;

use crate::domain::config::Relevance;
use crate::history::documents::{
    CommitId, Continuation, Conversation, ConversationState, Counts, DiffFacts, DiscoveredBy,
    Discovery, DiscoveryReason, FilePath, HistoryDiff, HistoryList, HistoryOverview, HistoryPrune,
    HistoryRule, HistoryRules, HistoryRun, HistoryUsage, Outcome, PruneMode, Recorded,
    RepositoryId, RuleDefinition, RuleSet, RuleVersion, Source, Timestamp, Unavailable, Url,
    VariableName, Violation, SCHEMA_VERSION,
};
use crate::history::query::{Filters, PruneQuery, PruneRuns, DEFAULT_DAYS};
use crate::history::Answer;

/// What stands for a fact that was never recorded.
const UNKNOWN: &str = "not recorded";

/// Rows under a heading, each column as wide as its widest cell.
fn table(heading: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = heading.iter().map(|cell| cell.chars().count()).collect();
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let line = |cells: Vec<&str>| {
        let padded: Vec<String> = cells
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        format!("{}\n", padded.join("  ").trim_end())
    };
    let mut out = line(heading.to_vec());
    for row in rows {
        out.push_str(&line(row.iter().map(String::as_str).collect()));
    }
    out
}

/// `2026-07-05 14:22` of a moment.
fn minute(at: &Timestamp) -> String {
    at.as_str()[..16].replace('T', " ")
}

fn day(at: &Timestamp) -> &str {
    &at.as_str()[..10]
}

fn repository(id: Option<&RepositoryId>) -> &str {
    id.map_or(UNKNOWN, RepositoryId::as_str)
}

fn short(commit: &CommitId) -> &str {
    &commit.as_str()[..7]
}

/// `a41c9e2..working tree` of a change.
fn change(diff: Option<&DiffFacts>, recorded: Option<Recorded>) -> String {
    let Some(diff) = diff else {
        return match recorded {
            Some(Recorded::OutcomesOnly) => UNKNOWN.to_string(),
            _ => "whole files".to_string(),
        };
    };
    let base = diff.base.as_ref().map_or("empty", short);
    let head = diff.head.as_ref().map_or("working tree", short);
    format!("{base}..{head}")
}

fn total(counts: &Counts) -> u64 {
    counts.pass
        + counts.fail
        + counts.not_relevant
        + counts.skipped
        + counts.ignored
        + counts.errored
}

/// `2 of 8 failed`: judged means passed or failed.
fn judged(counts: &Counts) -> String {
    format!("{} of {} failed", counts.fail, counts.pass + counts.fail)
}

/// Every outcome with its count, those that never occurred left out.
fn breakdown(counts: &Counts) -> String {
    let named = [
        (counts.pass, "passed"),
        (counts.fail, "failed"),
        (counts.not_relevant, "not relevant"),
        (counts.skipped, "skipped"),
        (counts.ignored, "ignored"),
        (counts.errored, "errored"),
    ];
    let said: Vec<String> = named
        .iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, name)| format!("{count} {name}"))
        .collect();
    match said.is_empty() {
        true => "no evaluations".to_string(),
        false => said.join(", "),
    }
}

fn word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Pass => "passed",
        Outcome::Fail => "failed",
        Outcome::NotRelevant => "not relevant",
        Outcome::Skipped => "skipped",
        Outcome::Ignored => "ignored",
        Outcome::Errored => "errored",
    }
}

fn mark(outcome: Outcome) -> char {
    match outcome {
        Outcome::Pass => '.',
        Outcome::Fail => 'F',
        Outcome::NotRelevant => 'o',
        Outcome::Skipped => '-',
        Outcome::Ignored => 'i',
        Outcome::Errored => '!',
    }
}

const LEGEND: &str = ". passed   F failed   o not relevant   - skipped   i ignored   ! errored";

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plural(count: u64, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn no_links<T>(answer: &Answer<T>) -> String {
    match &answer.links_unavailable {
        Some(why) => format!("\nNo links: {why}.\n"),
        None => String::new(),
    }
}

fn link(url: Option<&Url>) -> String {
    url.map(|url| format!("  {}\n", url.as_str()))
        .unwrap_or_default()
}

/// A source with its version, and the pin that chose it.
fn source_line(source: &Source) -> String {
    let mut line = source.id.as_str().to_string();
    if let Some(version) = &source.version {
        line.push_str(&format!("  version {}", version.as_str()));
    }
    if let Some(pin) = &source.pin {
        line.push_str(&format!(" (asked for @{})", pin.as_str()));
    }
    line
}

/// `rules/shared.yml:4` of what a config says.
fn place(path: Option<&FilePath>, id: &str, line: Option<u64>) -> String {
    let file = path.map_or(id, FilePath::as_str);
    match line {
        Some(line) => format!("{file}:{line}"),
        None => file.to_string(),
    }
}

fn overrides(rule: &RuleDefinition, indent: &str) -> String {
    rule.overrides
        .iter()
        .map(|change| {
            let at = place(None, change.source.id.as_str(), change.line);
            format!("{indent}{} changed by {at}\n", change.field.as_str())
        })
        .collect()
}

/// Every rule of `set` under its source, each line of it from `about`.
fn by_source(set: &RuleSet, about: impl Fn(&RuleDefinition) -> String) -> String {
    let mut out = String::new();
    for source in &set.sources {
        let rules: Vec<&RuleDefinition> = set
            .rules
            .iter()
            .filter(|rule| rule.source.id == source.id)
            .collect();
        if rules.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "\n{}\n{}",
            source_line(source),
            link(source.url.as_ref())
        ));
        for rule in rules {
            out.push_str(&about(rule));
        }
    }
    out
}

/// `rule-set`.
pub fn rule_set(answer: &Answer<RuleSet>) -> String {
    let set = &answer.document;
    let mut out = format!(
        "{} for {}\n",
        plural(set.rules.len() as u64, "rule", "rules"),
        set.repository
            .as_ref()
            .map_or("this directory", RepositoryId::as_str)
    );
    out.push_str(&by_source(set, |rule| {
        let at = place(
            rule.source.path.as_ref(),
            rule.source.id.as_str(),
            rule.line,
        );
        let condition = match &rule.relevance {
            Relevance::When(condition) => format!("    Only when: {}\n", one_line(condition)),
            Relevance::Always(false) => "    Never judged (relevance: false)\n".to_string(),
            Relevance::Always(true) => String::new(),
        };
        format!(
            "  {}  {at}\n    {}\n{condition}{}",
            rule.name,
            one_line(&rule.description),
            overrides(rule, "    ")
        )
    }));
    out.push_str(&no_links(answer));
    out
}

/// `history-overview`.
pub fn overview(document: &HistoryOverview) -> String {
    if document.repositories.is_empty() {
        return "No runs match.\n".to_string();
    }
    let rows: Vec<Vec<String>> = document
        .repositories
        .iter()
        .map(|row| {
            vec![
                match (&row.repository, &row.directory) {
                    (Some(id), _) => id.as_str().to_string(),
                    (None, Some(directory)) => directory.as_str().to_string(),
                    (None, None) => UNKNOWN.to_string(),
                },
                row.totals.runs.to_string(),
                row.totals.rules.to_string(),
                row.totals.failing_rules.to_string(),
                row.last_run.as_ref().map_or("never".to_string(), minute),
            ]
        })
        .collect();
    let totals = &document.totals;
    format!(
        "{}\n{}, {} evaluated, {} failing when last evaluated\n",
        table(
            &["REPOSITORY", "RUNS", "RULES", "FAILING", "LAST RUN"],
            &rows
        ),
        plural(totals.runs, "run", "runs"),
        plural(totals.rules, "rule", "rules"),
        totals.failing_rules
    )
}

/// How much of a list its page holds, and how to get the rest.
fn paging(shown: usize, total: u64, next: bool) -> String {
    match next {
        true => format!(
            "\n{shown} of {total} shown. More: --limit {total}, or --cursor with the \
             next_cursor of --format json\n"
        ),
        false => String::new(),
    }
}

/// `history-list`.
pub fn runs(answer: &Answer<HistoryList>) -> String {
    let document = &answer.document;
    if document.rows.is_empty() {
        return "No runs match.\n".to_string();
    }
    let mut heading = vec!["WHEN", "REPOSITORY", "CHANGE", "RESULT", "RUN"];
    // Where there is only this machine's history there is nothing to tell apart.
    let several = document.discovery.len() > 1;
    if several {
        heading.push("DISCOVERED BY");
    }
    let rows: Vec<Vec<String>> = document
        .rows
        .iter()
        .map(|row| {
            let mut cells = vec![
                minute(&row.timestamp),
                repository(row.repository.as_ref()).to_string(),
                change(row.diff.as_ref(), Some(row.recorded)),
                judged(&row.counts),
                row.id.as_str().to_string(),
            ];
            if several {
                cells.push(row.discovered_by.clone().into());
            }
            cells
        })
        .collect();
    let mut out = table(&heading, &rows);
    out.push_str(&paging(
        document.rows.len(),
        document.total,
        document.next_cursor.is_some(),
    ));
    out.push_str(&no_links(answer));
    out
}

/// What changed, with each file's counts and the addresses of it.
fn change_lines(diff: &DiffFacts) -> String {
    let mut out = String::new();
    for file in &diff.files {
        let counts = match (file.added, file.removed) {
            (Some(added), Some(removed)) => format!("+{added} -{removed}"),
            _ => "binary".to_string(),
        };
        out.push_str(&format!("  {}  {counts}\n", file.path.as_str()));
    }
    let addresses = [
        ("base", &diff.base_url),
        ("head", &diff.head_url),
        ("change", &diff.compare_url),
    ];
    for (what, url) in addresses {
        if let Some(url) = url {
            out.push_str(&format!("  {what}: {}\n", url.as_str()));
        }
    }
    out
}

fn violation(found: &Violation) -> String {
    let message = found.message.as_deref().map(one_line);
    let message = message.as_deref().unwrap_or("violation");
    match &found.file {
        Some(file) => {
            let end = found.end_line.map(|end| format!("-{end}"));
            let at = place(Some(file), "", found.line);
            format!("{at}{}: {message}", end.unwrap_or_default())
        }
        None => message.to_string(),
    }
}

/// `history-run`.
pub fn run(answer: &Answer<HistoryRun>) -> String {
    let document = &answer.document;
    let row = &document.row;
    let mut out = format!(
        "Run {}  {}\n  {} in {}\n",
        row.id.as_str(),
        minute(&row.timestamp),
        row.command.as_str(),
        row.directory.as_ref().map_or(UNKNOWN, |d| d.as_str())
    );
    out.push_str(&format!(
        "  repository: {}\n",
        repository(row.repository.as_ref())
    ));
    if let DiscoveredBy::Plugin(name) = &row.discovered_by {
        out.push_str(&format!("  discovered by: {}\n", name.as_str()));
    }
    for (what, labels) in [
        ("labels", &row.labels),
        ("harness labels", &row.harness_labels),
    ] {
        if !labels.is_empty() {
            let said: Vec<String> = labels
                .iter()
                .map(|(k, v)| format!("{}={}", k.as_str(), v.as_str()))
                .collect();
            out.push_str(&format!("  {what}: {}\n", said.join(", ")));
        }
    }
    out.push_str(&format!(
        "\n{}: {}\n\n{}\n",
        judged(&row.counts),
        breakdown(&row.counts),
        change(row.diff.as_ref(), Some(row.recorded))
    ));
    if let Some(diff) = &row.diff {
        out.push_str(&change_lines(diff));
    }

    let outcomes: HashMap<&str, _> = document
        .outcomes
        .iter()
        .map(|outcome| (outcome.rule_id.as_str(), outcome))
        .collect();
    let came_out = |id: &str| {
        let Some(outcome) = outcomes.get(id) else {
            return String::new();
        };
        let mut said = String::new();
        if let Some(votes) = outcome.votes.filter(|votes| votes.total > 1) {
            said.push_str(&format!(
                "    {} of {} judges held\n",
                votes.hold, votes.total
            ));
        }
        if let Some(rationale) = &outcome.rationale {
            said.push_str(&format!("    {}\n", one_line(rationale)));
        }
        for found in &outcome.violations {
            said.push_str(&format!("    {}\n", violation(found)));
        }
        if !outcome.conversations.is_empty() {
            let asked: Vec<String> = outcome.conversations.iter().map(u32::to_string).collect();
            said.push_str(&format!("    conversation {}\n", asked.join(", ")));
        }
        said
    };
    match &document.rule_set {
        Some(set) => out.push_str(&by_source(set, |rule| {
            let id = rule.id.as_str();
            let result = outcomes.get(id).map_or("not selected", |o| word(o.outcome));
            let at = place(
                rule.source.path.as_ref(),
                rule.source.id.as_str(),
                rule.line,
            );
            format!(
                "  {result:<12}  {}  {at}\n{}{}",
                rule.name,
                overrides(rule, "    "),
                came_out(id)
            )
        })),
        None => {
            out.push_str("\nAn older llmlint recorded this run: its outcomes and nothing more.\n");
            for outcome in &document.outcomes {
                let id = outcome.rule_id.as_str();
                let name = id.trim_start_matches('#');
                out.push_str(&format!(
                    "  {:<12}  {name}\n{}",
                    word(outcome.outcome),
                    came_out(id)
                ));
            }
        }
    }
    for error in &document.errors {
        out.push_str(&format!("\nerror: {error}\n"));
    }
    if !document.conversations.is_empty() {
        out.push_str(&format!(
            "\nConversations (llmlint history conversation {} <INDEX>):\n",
            row.id.as_str()
        ));
        for (index, conversation) in document.conversations.iter().enumerate() {
            out.push_str(&format!("  {index}  {}\n", conversation_line(conversation)));
        }
    }
    out.push_str(&no_links(answer));
    out
}

fn conversation_line(conversation: &Conversation) -> String {
    let harness = conversation
        .harness
        .as_ref()
        .map_or(UNKNOWN, |h| h.as_str());
    let held = match (&conversation.state, &conversation.session) {
        (ConversationState::Recorded, Some(session)) => session.as_str(),
        _ => "not recorded: oneharness's history was off",
    };
    let model = conversation.model.as_ref();
    let model = model
        .map(|m| format!(" {}", m.as_str()))
        .unwrap_or_default();
    format!(
        "{harness}{model}, {}: {held}",
        plural(conversation.rules.len() as u64, "rule", "rules")
    )
}

/// `history-diff`.
pub fn diff(answer: &Answer<HistoryDiff>) -> String {
    let document = &answer.document;
    let mut out = format!("Run {}\n", document.run.as_str());
    match (&document.diff, &document.patch, document.unavailable) {
        (None, _, None) => out.push_str("It judged whole files, not a change.\n"),
        (None, ..) => out.push_str("An older llmlint recorded it, without what it judged.\n"),
        (Some(facts), patch, why) => {
            out.push_str(&format!(
                "{}\n{}",
                change(Some(facts), None),
                change_lines(facts)
            ));
            match (patch, why) {
                (Some(patch), _) => out.push_str(&format!("\n{patch}")),
                (None, Some(Unavailable::NotRecorded)) => {
                    out.push_str("\nIts text was not kept (history.diffs was off).\n");
                }
                (None, why) => {
                    let why = why.map_or("gone", |why| state(why));
                    out.push_str(&format!("\nIts text is {why}.\n"));
                }
            }
        }
    }
    out.push_str(&no_links(answer));
    out
}

fn state(why: Unavailable) -> &'static str {
    match why {
        Unavailable::NotRecorded => "not recorded",
        Unavailable::Missing => "missing",
        Unavailable::Unreadable => "unreadable",
        Unavailable::Unreachable => "unreachable",
    }
}

/// Why a conversation has no transcript to print.
pub fn no_transcript(why: Unavailable) -> String {
    let because = match why {
        Unavailable::NotRecorded => {
            "oneharness's own history was off when this was judged (turn it on with \
             ONEHARNESS_HISTORY=1)"
        }
        Unavailable::Missing => "oneharness recorded it and no longer has its file",
        Unavailable::Unreadable => "what holds it cannot read it",
        Unavailable::Unreachable => "what holds it did not answer",
    };
    format!("No transcript, {}: {because}.", state(why))
}

/// `history-rules`.
pub fn rules(answer: &Answer<HistoryRules>) -> String {
    let document = &answer.document;
    if document.rows.is_empty() {
        return "No rules match.\n".to_string();
    }
    let mut out = String::new();
    for counted in &document.sources {
        let rows: Vec<Vec<String>> = document
            .rows
            .iter()
            .filter(|row| row.definition.source.id == counted.source.id)
            .map(|row| {
                vec![
                    format!("  {}", row.definition.name),
                    judged(&row.counts),
                    plural(total(&row.counts), "evaluation", "evaluations"),
                    row.recent.iter().map(|r| mark(r.outcome)).collect(),
                    row.last_evaluated
                        .as_ref()
                        .map_or("never evaluated".to_string(), minute),
                ]
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        out.push_str(&format!(
            "{}\n{}  {}: {}\n",
            source_line(&counted.source),
            link(counted.source.url.as_ref()),
            judged(&counted.counts),
            breakdown(&counted.counts)
        ));
        out.push_str(&table(
            &["  RULE", "RESULT", "EVALUATED", "LATEST 20", "LAST"],
            &rows,
        ));
        out.push('\n');
    }
    out.push_str(&format!("{LEGEND}\n"));
    out.push_str(&paging(
        document.rows.len(),
        document.total,
        document.next_cursor.is_some(),
    ));
    out.push_str(&no_links(answer));
    out
}

/// Each wording by the day it was first seen, or by as much more as tells it from
/// the others.
fn wordings(versions: &[RuleVersion]) -> HashMap<&str, String> {
    let names = |version: &RuleVersion| {
        let at = &version.first_seen;
        let second = at.as_str()[..19].replace('T', " ");
        let digest = format!("{second} {}", &version.digest.as_str()[..8]);
        [day(at).to_string(), minute(at), second, digest]
    };
    versions
        .iter()
        .map(|version| {
            let own = names(version);
            let told_apart = (0..own.len()).find(|precision| {
                versions
                    .iter()
                    .filter(|other| names(other)[*precision] == own[*precision])
                    .count()
                    == 1
            });
            let name = own[told_apart.unwrap_or(own.len() - 1)].clone();
            (version.digest.as_str(), name)
        })
        .collect()
}

/// `history-rule`, with every outcome its counts cover, newest first, as one line
/// `width` columns wide.
pub fn rule(
    answer: &Answer<HistoryRule>,
    outcomes: &[Outcome],
    filters: &Filters,
    width: usize,
) -> String {
    let document = &answer.document;
    let definition = &document.definition;
    let mut out = format!(
        "{}\n{}\n{}  {}\n{}{}",
        definition.name,
        definition.description.trim(),
        source_line(&definition.source),
        place(
            definition.source.path.as_ref(),
            definition.source.id.as_str(),
            definition.line
        ),
        link(definition.url.as_ref()),
        overrides(definition, "  ")
    );

    let covering = match (&filters.since, &filters.until) {
        (None, None) => format!("in the last {DEFAULT_DAYS} days"),
        (Some(since), None) => format!("since {}", since.start().as_str()),
        (None, Some(until)) => format!("until {}", until.end().as_str()),
        (Some(since), Some(until)) => format!(
            "from {} to {}",
            since.start().as_str(),
            until.end().as_str()
        ),
    };
    out.push_str(&format!(
        "\n{}. {} {covering}:\n{}\n",
        judged(&document.counts),
        plural(total(&document.counts), "evaluation", "evaluations"),
        breakdown(&document.counts)
    ));
    if !outcomes.is_empty() {
        let shown = outcomes.len().min(width.max(1));
        let strip: String = outcomes[..shown].iter().rev().map(|o| mark(*o)).collect();
        let of = match shown == outcomes.len() {
            true => format!("all {shown} shown"),
            false => format!("latest {shown} of {} shown", outcomes.len()),
        };
        out.push_str(&format!("\n{strip}\n{LEGEND}   ({of})\n"));
    }

    let named = wordings(&document.versions);
    if !document.evaluations.is_empty() {
        let rows: Vec<Vec<String>> = document
            .evaluations
            .iter()
            .map(|evaluation| {
                let mut why: Vec<String> =
                    evaluation.rationale.iter().map(|r| one_line(r)).collect();
                why.extend(evaluation.violations.iter().map(violation));
                vec![
                    minute(&evaluation.timestamp),
                    repository(evaluation.repository.as_ref()).to_string(),
                    change(evaluation.diff.as_ref(), None),
                    word(evaluation.outcome).to_string(),
                    evaluation
                        .definition_digest
                        .as_ref()
                        .and_then(|digest| named.get(digest.as_str()).cloned())
                        .unwrap_or_else(|| UNKNOWN.to_string()),
                    evaluation.run.as_str().to_string(),
                    match why.is_empty() {
                        true => UNKNOWN.to_string(),
                        false => why.join(" | "),
                    },
                ]
            })
            .collect();
        out.push('\n');
        out.push_str(&table(
            &[
                "WHEN",
                "REPOSITORY",
                "CHANGE",
                "OUTCOME",
                "WORDING",
                "RUN",
                "WHY",
            ],
            &rows,
        ));
    }
    if !document.evaluations.is_empty() {
        out.push_str(
            "\nWhat a run judged: llmlint history run <RUN>. What its judge said: llmlint history \
             conversation <RUN> <INDEX>\n",
        );
    }
    if document.versions.len() > 1 {
        out.push_str("\nA wording is named by when it was first seen:\n");
        for version in &document.versions {
            out.push_str(&format!(
                "  {}  {}\n",
                named[version.digest.as_str()],
                one_line(&version.description)
            ));
        }
    }
    out.push_str(&paging(
        document.evaluations.len(),
        document.total,
        document.next_cursor.is_some(),
    ));
    out.push_str(&no_links(answer));
    out
}

/// `1.5 MB` of a count of bytes.
fn size(bytes: u64) -> String {
    let steps = [(1_000_000_000, "GB"), (1_000_000, "MB"), (1_000, "KB")];
    match steps.iter().find(|(step, _)| bytes >= *step) {
        Some((step, unit)) => format!("{:.1} {unit}", bytes as f64 / *step as f64),
        None => plural(bytes, "byte", "bytes"),
    }
}

/// `history-usage`.
pub fn usage(document: &HistoryUsage) -> String {
    let mut out = format!(
        "{}\n{} in {}, {} of it diffs\n",
        document.directory.as_str(),
        size(document.bytes),
        plural(document.runs, "run", "runs"),
        size(document.diff_bytes)
    );
    if let (Some(oldest), Some(newest)) = (&document.oldest, &document.newest) {
        out.push_str(&format!("from {} to {}\n", minute(oldest), minute(newest)));
        let rows: Vec<Vec<String>> = document
            .repositories
            .iter()
            .map(|row| {
                vec![
                    repository(row.repository.as_ref()).to_string(),
                    row.runs.to_string(),
                    size(row.bytes),
                ]
            })
            .collect();
        out.push('\n');
        out.push_str(&table(&["REPOSITORY", "RUNS", "SIZE"], &rows));
        out.push_str("\nRemove old runs with `llmlint history prune --before DATE`.\n");
    }
    if !document.discovered.is_empty() {
        let rows: Vec<Vec<String>> = document
            .discovered
            .iter()
            .map(|one| vec![one.name.as_str().to_string(), size(one.bytes)])
            .collect();
        out.push_str("\nApart from it, what discovery plugins gave:\n");
        out.push_str(&table(&["DISCOVERY PLUGIN", "SIZE"], &rows));
    }
    out
}

/// Why a discovery plugin is unavailable, `answered` being the `schema_version` it
/// spoke where that is why.
fn unavailable(plugin: &Discovery, reason: DiscoveryReason, answered: Option<u64>) -> String {
    let why = match reason {
        DiscoveryReason::NotYetReached => return "not asked yet".to_string(),
        DiscoveryReason::NotStarted => "its program could not be started".to_string(),
        DiscoveryReason::Crashed => "it ended without answering".to_string(),
        DiscoveryReason::TimedOut => "it did not answer in time".to_string(),
        DiscoveryReason::InvalidAnswer => {
            "its answer was not the document it was asked for".to_string()
        }
        DiscoveryReason::UnsupportedVersion => match answered {
            Some(answered) => {
                format!("it speaks schema_version {answered} and llmlint reads {SCHEMA_VERSION}")
            }
            None => format!("it speaks a schema_version other than {SCHEMA_VERSION}"),
        },
        DiscoveryReason::Config if !plugin.missing_env.is_empty() => {
            let names: Vec<&str> = plugin
                .missing_env
                .iter()
                .map(VariableName::as_str)
                .collect();
            format!(
                "its entry names variables that are not set: {}",
                names.join(", ")
            )
        }
        DiscoveryReason::Config => "its configuration is wrong".to_string(),
        DiscoveryReason::Auth => "it was refused access".to_string(),
        DiscoveryReason::RateLimited => "it must wait before asking again".to_string(),
        DiscoveryReason::Unavailable => "what it reads from is unavailable".to_string(),
    };
    match plugin.retry_after_seconds {
        Some(seconds) => format!(
            "unavailable, {why} (try again after {})",
            plural(seconds, "second", "seconds")
        ),
        None => format!("unavailable, {why}"),
    }
}

/// A line for each discovery plugin: where it stood when last asked, which is as old
/// as what it adds to an answer. Nothing where there is none.
pub fn standing(plugins: &[(&Discovery, Option<u64>)]) -> String {
    if plugins.is_empty() {
        return String::new();
    }
    let rows: Vec<Vec<String>> = plugins
        .iter()
        .map(|(plugin, answered)| {
            let reached = plugin.last_reached.as_ref();
            let mut said = vec![reached.map_or("never reached".to_string(), |at| {
                format!("last reached {}", minute(at))
            })];
            if let Some(reason) = plugin.reason {
                said.push(unavailable(plugin, reason, *answered));
            }
            if plugin.more == Continuation::More {
                said.push("there is more to fetch".to_string());
            }
            vec![plugin.name.as_str().to_string(), said.join("; ")]
        })
        .collect();
    format!(
        "\n{}\nAsk them for what is new with --refresh.\n",
        table(&["DISCOVERY PLUGIN", "STATE"], &rows)
    )
}

/// `history-prune`.
pub fn prune(document: &HistoryPrune, query: &PruneQuery) -> String {
    let runs = plural(document.runs, "run", "runs");
    let freed = size(document.bytes);
    let mut out = match document.applied {
        PruneMode::Applied => format!("Removed {runs}, freeing {freed}.\n"),
        PruneMode::Counted => format!(
            "Would remove {runs}, freeing {freed}. Nothing was removed; add --yes to remove.\n"
        ),
    };
    if let PruneRuns::Named(ids) = &query.runs {
        let gone = (ids.len() as u64).saturating_sub(document.runs);
        if gone > 0 {
            out.push_str(&format!("Already gone: {}.\n", plural(gone, "run", "runs")));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(digest: char, first_seen: &str) -> RuleVersion {
        let at = Timestamp::try_from(first_seen.to_string()).unwrap();
        RuleVersion {
            digest: digest.to_string().repeat(64).try_into().unwrap(),
            description: "It holds.".into(),
            first_seen: at.clone(),
            last_seen: at,
        }
    }

    #[test]
    fn wordings_first_seen_on_one_day_are_told_apart() {
        let versions = [
            version('a', "2026-07-05T14:22:10Z"),
            version('b', "2026-07-05T14:22:10Z"),
            version('c', "2026-07-05T09:00:00Z"),
            version('d', "2026-07-04T09:00:00Z"),
        ];
        let named = wordings(&versions);
        let name = |digest: char| named[digest.to_string().repeat(64).as_str()].clone();
        assert_eq!(name('d'), "2026-07-04");
        assert_eq!(name('c'), "2026-07-05 09:00");
        assert_eq!(name('a'), "2026-07-05 14:22:10 aaaaaaaa");
        assert_eq!(name('b'), "2026-07-05 14:22:10 bbbbbbbb");
    }

    #[test]
    fn a_table_aligns_its_columns_by_characters() {
        let rows = vec![vec!["é".to_string(), "x".to_string()]];
        assert_eq!(table(&["AB", "C"], &rows), "AB  C\né   x\n");
    }

    #[test]
    fn sizes_read_in_the_unit_that_suits_them() {
        assert_eq!(size(1), "1 byte");
        assert_eq!(size(48_640), "48.6 KB");
        assert_eq!(size(3_300_000_000), "3.3 GB");
    }
}
