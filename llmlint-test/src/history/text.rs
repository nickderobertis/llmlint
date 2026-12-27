//! What the answers about past suite runs look like to a person. Pure: each
//! function turns one document into text.

use serde::Deserialize;
use serde_json::Value;

use super::HistoryAnswer;
use crate::documents::{
    CaseResult, CaseRun, CaseStatus, Continuation, ConversationState, Counts, DiscoveredBy,
    Discovery, DiscoveryReason, Expectation, ExpectationResult, Expected, LintPart,
    LintUnavailable, Outcome, PruneMode, RepositoryId, RuleRef, SuiteRow, TestCase, TestCases,
    TestEvaluations, TestLint, TestPrune, TestSuite, TestSuites, TestUsage, Timestamp, Unavailable,
    Url, VariableName, Violation, SCHEMA_VERSION,
};
use crate::report::quoted;

/// What stands for a fact that was never recorded.
const UNKNOWN: &str = "not recorded";

/// Where a discovery plugin stands, and the `schema_version` it last answered with
/// where that is why it is unavailable.
pub type Standing = (Discovery, Option<u64>);

/// `answer` for a terminal; `transcript` is the text of the conversation it holds,
/// when it holds one, and `plugins` every discovery plugin there is. No control
/// character is left in it, since what a judge, a commit or a plugin says must not
/// steer a terminal.
pub fn human(answer: &HistoryAnswer, transcript: Option<&str>, plugins: &[Standing]) -> String {
    let text = match answer {
        HistoryAnswer::Suites(document) => suites(document) + &standing(plugins),
        HistoryAnswer::Suite(document) => suite(document) + &standing(plugins),
        HistoryAnswer::Cases(document) => cases(document) + &standing(plugins),
        HistoryAnswer::Case(document) => case(document) + &standing(plugins),
        HistoryAnswer::Evaluations(document) => evaluations(document) + &standing(plugins),
        HistoryAnswer::Usage(document) => usage(document) + &standing(plugins),
        HistoryAnswer::Lint(document) => lint(document, transcript),
        HistoryAnswer::Prune(document) => prune(document),
        HistoryAnswer::Refresh(_) if plugins.is_empty() => "No other source was asked.\n".into(),
        HistoryAnswer::Refresh(_) => standing(plugins).trim_start().to_string(),
    };
    let plain = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    text.chars().filter(plain).collect()
}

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

fn repository(id: Option<&RepositoryId>) -> &str {
    id.map_or(UNKNOWN, RepositoryId::as_str)
}

/// A repository, or the directory of one with no hosted name.
fn home(row: &SuiteRow) -> &str {
    let directory = row.directory.as_ref().map_or(UNKNOWN, |d| d.as_str());
    row.repository.as_ref().map_or(directory, |r| r.as_str())
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plural(count: u64, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// `3 of 4 as expected`, of every case the suite run ran.
fn as_expected(row: &SuiteRow) -> String {
    format!("{} of {} as expected", row.passed_count, row.case_count)
}

/// `failed`, with a mark where the case did not answer as expected.
fn ended(status: &CaseStatus, passed: CaseResult) -> String {
    match passed {
        CaseResult::AsExpected => status.as_str().to_string(),
        CaseResult::NotAsExpected => format!("{} !", status.as_str()),
    }
}

fn link(url: Option<&Url>) -> String {
    url.map(|url| format!("  {}\n", url.as_str()))
        .unwrap_or_default()
}

/// How much of a list its page holds, and how to get the rest.
fn paging(shown: usize, total: u64, more: bool) -> String {
    match more {
        true => format!(
            "\n{shown} of {total} shown. More: --limit {total}, or --cursor with the \
             next_cursor of --format json\n"
        ),
        false => String::new(),
    }
}

fn suites(document: &TestSuites) -> String {
    if document.rows.is_empty() {
        return "No suite runs match.\n".to_string();
    }
    // One source is no news.
    let several = document.discovery.len() > 1;
    let rows: Vec<Vec<String>> = document
        .rows
        .iter()
        .map(|row| {
            let mut cells = vec![
                minute(&row.started),
                home(row).to_string(),
                as_expected(row),
                row.id.as_str().to_string(),
            ];
            cells.extend(several.then(|| row.discovered_by.clone().into()));
            cells
        })
        .collect();
    let mut heading = vec!["WHEN", "REPOSITORY", "RESULT", "SUITE RUN"];
    heading.extend(several.then_some("DISCOVERED BY"));
    let mut out = table(&heading, &rows);
    let more = document.next_cursor.is_some();
    out.push_str(&paging(document.rows.len(), document.total, more));
    out
}

fn suite(document: &TestSuite) -> String {
    let row = &document.row;
    let mut out = format!(
        "Suite run {}  {}\n  {}\n",
        row.id.as_str(),
        minute(&row.started),
        home(row)
    );
    let llmlint = row.llmlint_version.as_ref().map_or(UNKNOWN, |v| v.as_str());
    out.push_str(&format!(
        "  llmlint-test {}, llmlint {llmlint}\n",
        row.tool_version.as_str()
    ));
    if let DiscoveredBy::Plugin(name) = &row.discovered_by {
        out.push_str(&format!("  discovered by: {}\n", name.as_str()));
    }
    if !row.harness_labels.is_empty() {
        let labels: Vec<String> = row
            .harness_labels
            .iter()
            .map(|(key, value)| format!("{}={}", key.as_str(), value.as_str()))
            .collect();
        out.push_str(&format!("  harness labels: {}\n", labels.join(", ")));
    }
    out.push_str(&format!("\n{}\n", as_expected(row)));
    for case in &document.cases {
        out.push_str(&format!("\n{}\n{}", &*case.name, case_run(case)));
    }
    out
}

/// How one run of a case went, from its status down.
fn case_run(run: &CaseRun) -> String {
    let mut out = format!(
        "  {} ({:.2}s)\n",
        ended(&run.status, run.passed),
        run.seconds
    );
    if let Some(reason) = &run.reason {
        out.push_str(&format!("  {}\n", one_line(reason)));
    }
    let subject = run.subject.as_deref().unwrap_or("no subject");
    out.push_str(&format!("  commit {} {subject}\n", &run.commit[..12]));
    if let Some(number) = run.pull_request {
        out.push_str(&format!("  {number}\n"));
    }
    out.push_str(&link(run.url.as_ref()));
    for expectation in &run.expectations {
        out.push_str(&expected(expectation));
    }
    match &run.lint_run {
        Some(id) => out.push_str(&format!("  lint run {}\n", id.as_str())),
        None => out.push_str("  no lint run\n"),
    }
    for conversation in &run.conversations {
        let state = match conversation.state {
            ConversationState::Recorded => "recorded",
            ConversationState::NotRecorded => "not recorded",
        };
        out.push_str(&format!("  conversation {} {state}\n", conversation.index));
    }
    out
}

fn expected(expectation: &Expectation) -> String {
    let mark = match expectation.met {
        Some(ExpectationResult::Met) => "ok",
        Some(ExpectationResult::Unmet) => "NOT MET",
        None => "undecided",
    };
    let (asked, text) = match &expectation.expected {
        Expected::Result(verdict) => (format!("result {}", verdict.as_str()), None),
        Expected::Relevant(relevant) => (format!("relevant {}", bool::from(*relevant)), None),
        Expected::Rationale(says) => (format!("rationale {:?}", &**says), None),
        Expected::At(place) => (format!("at {place}"), Some(&place.text)),
    };
    let mut out = format!("  {mark} {}: {asked}", expectation.rule.name);
    if let Some(actual) = expectation.actual {
        out.push_str(&format!(" (llmlint: {})", word(actual)));
    }
    out.push('\n');
    if let Some(text) = text.filter(|text| !text.is_empty()) {
        out.push_str(&quoted(text));
    }
    for place in &expectation.cited {
        out.push_str(&format!("      llmlint named {place}\n"));
    }
    for (what, said) in [
        ("rationale", &expectation.rationale),
        ("why", &expectation.reason),
    ] {
        if let Some(said) = said {
            out.push_str(&format!("      {what}: {}\n", one_line(said)));
        }
    }
    out
}

fn word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Pass => "pass",
        Outcome::Fail => "fail",
        Outcome::NotRelevant => "not relevant",
        Outcome::Skipped => "skipped",
        Outcome::Ignored => "ignored",
        Outcome::Errored => "errored",
    }
}

fn cases(document: &TestCases) -> String {
    if document.rows.is_empty() {
        return "No cases match.\n".to_string();
    }
    let rows: Vec<Vec<String>> = document
        .rows
        .iter()
        .map(|row| {
            // Oldest first, one mark a run.
            let recent = row.recent.iter().map(|run| match run.passed {
                CaseResult::AsExpected => '.',
                CaseResult::NotAsExpected => '!',
            });
            vec![
                row.name.to_string(),
                ended(&row.status, row.passed),
                minute(&row.last_run),
                recent.collect(),
                repository(row.repository.as_ref()).to_string(),
            ]
        })
        .collect();
    let mut out = table(
        &["CASE", "LAST STATUS", "LAST RUN", "RECENT", "REPOSITORY"],
        &rows,
    );
    out.push_str("\n. as expected   ! not as expected\n");
    let more = document.next_cursor.is_some();
    out.push_str(&paging(document.rows.len(), document.total, more));
    out
}

fn rule_line(rule: &RuleRef) -> &str {
    rule.id.as_ref().map_or(&*rule.name, |id| id.as_str())
}

fn case(document: &TestCase) -> String {
    let row = &document.row;
    let mut out = format!(
        "{}  {}\n  {}\n",
        &*row.name,
        ended(&row.status, row.passed),
        repository(row.repository.as_ref())
    );
    for rule in &row.rules {
        out.push_str(&format!("  expects something of {}\n", rule_line(rule)));
    }
    if document.runs.is_empty() {
        out.push_str(&format!(
            "\nNo run matches; it last ran {}.\n",
            minute(&row.last_run)
        ));
    }
    for run in &document.runs {
        out.push_str(&format!(
            "\n{}  suite run {}\n{}",
            minute(&run.timestamp),
            run.suite.as_str(),
            case_run(&run.run)
        ));
    }
    let more = document.next_cursor.is_some();
    out.push_str(&paging(document.runs.len(), document.total, more));
    out
}

/// Every outcome with its count, those that never occurred left out.
fn breakdown(counts: &Counts) -> String {
    let said: Vec<String> = [
        (counts.pass, "passed"),
        (counts.fail, "failed"),
        (counts.not_relevant, "not relevant"),
        (counts.skipped, "skipped"),
        (counts.ignored, "ignored"),
        (counts.errored, "errored"),
    ]
    .iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, name)| format!("{count} {name}"))
    .collect();
    match said.is_empty() {
        true => "no evaluations".to_string(),
        false => said.join(", "),
    }
}

fn violation(found: &Violation) -> String {
    let message = found.message.as_deref().map(one_line);
    let message = message.as_deref().unwrap_or("violation");
    let Some(file) = &found.file else {
        return message.to_string();
    };
    let line = found.line.map(|line| format!(":{line}"));
    let end = found.end_line.map(|line| format!("-{line}"));
    format!(
        "{}{}{}: {message}",
        file.as_str(),
        line.unwrap_or_default(),
        end.unwrap_or_default()
    )
}

fn evaluations(document: &TestEvaluations) -> String {
    let mut out = format!(
        "{}\n{}\n{}\n",
        rule_line(&document.rule),
        link(document.rule.url.as_ref()).trim_end(),
        breakdown(&document.counts)
    );
    for version in &document.versions {
        out.push_str(&format!(
            "\nWording {} from {} to {}\n  {}\n",
            &version.digest.as_str()[..12],
            minute(&version.first_seen),
            minute(&version.last_seen),
            one_line(&version.description)
        ));
    }
    for evaluation in &document.evaluations {
        let wording = evaluation.definition_digest.as_ref();
        out.push_str(&format!(
            "\n{}  {}  {}\n  suite run {}, commit {}, wording {}\n",
            minute(&evaluation.timestamp),
            word(evaluation.outcome),
            &*evaluation.case,
            evaluation.suite.as_str(),
            &evaluation.commit[..12],
            wording.map_or(UNKNOWN, |digest| &digest.as_str()[..12])
        ));
        if let Some(rationale) = &evaluation.rationale {
            out.push_str(&format!("  {}\n", one_line(rationale)));
        }
        for found in &evaluation.violations {
            out.push_str(&format!("  {}\n", violation(found)));
        }
    }
    let more = document.next_cursor.is_some();
    out.push_str(&paging(document.evaluations.len(), document.total, more));
    out
}

fn lint(document: &TestLint, transcript: Option<&str>) -> String {
    let mut out = format!(
        "Case {:?} of suite run {}\n\n",
        &*document.case,
        document.suite.as_str()
    );
    if let Some(why) = document.unavailable {
        let needs = document.needs.as_ref().map_or("newer", |v| v.as_str());
        out.push_str(&match why {
            LintUnavailable::NoLintRun => "llmlint never ran for it.\n".to_string(),
            LintUnavailable::Missing => "Its lint run is gone.\n".to_string(),
            LintUnavailable::OlderLlmlint => format!(
                "The llmlint here is older than the one that wrote its lint run; install llmlint \
                 {needs} or later.\n"
            ),
            LintUnavailable::Unreachable => {
                "The discovery plugin that holds its lint run did not answer.\n".to_string()
            }
        });
        return out;
    }
    match document.what {
        LintPart::Run => {
            if let Some(run) = &document.run {
                out.push_str(&lint_run(&Value::Object(run.0.clone())));
            }
        }
        LintPart::Diff => {
            let told = document.diff.as_ref();
            match told.and_then(|diff| diff.0.get("patch")?.as_str()) {
                Some(patch) => out.push_str(patch),
                None => out.push_str("The text of its diff was not kept.\n"),
            }
        }
        LintPart::Conversation => {
            let told = document.conversation.as_ref();
            let why = told.and_then(|c| Unavailable::deserialize(c.0.get("unavailable")?).ok());
            out.push_str(match why {
                None => transcript.unwrap_or_default(),
                Some(Unavailable::NotRecorded) => {
                    "This conversation was not recorded: oneharness kept no history then.\n"
                }
                Some(Unavailable::Missing) => {
                    "This conversation is gone from the history oneharness kept it in.\n"
                }
                Some(Unavailable::Unreadable) => {
                    "This conversation is there, and oneharness cannot read it.\n"
                }
                Some(Unavailable::Unreachable) => {
                    "The discovery plugin that holds this conversation did not answer.\n"
                }
            });
        }
    }
    out
}

/// The parts of llmlint's `history-run` a person looks for first.
fn lint_run(run: &Value) -> String {
    let text = |value: &Value| value.as_str().unwrap_or(UNKNOWN).to_string();
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let mut out = format!("Lint run {}\n", text(&run["id"]));
    for outcome in list(&run["outcomes"]) {
        out.push_str(&format!(
            "\n{}  {}\n",
            text(&outcome["outcome"]),
            text(&outcome["rule_id"])
        ));
        if let Some(rationale) = outcome["rationale"].as_str() {
            out.push_str(&format!("  {}\n", one_line(rationale)));
        }
        for found in list(&outcome["violations"]) {
            if let Ok(found) = serde_json::from_value::<Violation>(found) {
                out.push_str(&format!("  {}\n", violation(&found)));
            }
        }
    }
    for error in list(&run["errors"]) {
        out.push_str(&format!("\nerror: {}\n", text(&error)));
    }
    let conversations = list(&run["conversations"]);
    if !conversations.is_empty() {
        out.push('\n');
    }
    for (index, conversation) in conversations.iter().enumerate() {
        out.push_str(&format!(
            "conversation {index} {}\n",
            text(&conversation["state"])
        ));
    }
    out
}

/// `61.4 kB` of a count of bytes.
fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    match unit {
        0 => format!("{bytes} B"),
        _ => format!("{value:.1} {}", UNITS[unit]),
    }
}

fn usage(document: &TestUsage) -> String {
    let mut out = format!(
        "{}\n  {} in {}, {} of it lint runs\n",
        document.directory.as_str(),
        size(document.bytes),
        plural(document.suites, "suite run", "suite runs"),
        size(document.lint_bytes)
    );
    if let (Some(oldest), Some(newest)) = (&document.oldest, &document.newest) {
        out.push_str(&format!(
            "  from {} to {}\n",
            minute(oldest),
            minute(newest)
        ));
    }
    if !document.repositories.is_empty() {
        let rows: Vec<Vec<String>> = document
            .repositories
            .iter()
            .map(|row| {
                vec![
                    repository(row.repository.as_ref()).to_string(),
                    row.suites.to_string(),
                    size(row.bytes),
                ]
            })
            .collect();
        out.push('\n');
        out.push_str(&table(&["REPOSITORY", "SUITE RUNS", "SIZE"], &rows));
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
        DiscoveryReason::UnsupportedVersion => {
            let spoken = answered.map_or("another".to_string(), |version| version.to_string());
            format!("it speaks schema_version {spoken} and llmlint-test reads {SCHEMA_VERSION}")
        }
        DiscoveryReason::Config if !plugin.missing_env.is_empty() => {
            let names = plugin.missing_env.iter().map(VariableName::as_str);
            format!(
                "its entry names variables that are not set: {}",
                names.collect::<Vec<_>>().join(", ")
            )
        }
        DiscoveryReason::Config => "its configuration is wrong".to_string(),
        DiscoveryReason::Auth => "it was refused access".to_string(),
        DiscoveryReason::RateLimited => "it must wait before asking again".to_string(),
        DiscoveryReason::Unavailable => "what it reads from is unavailable".to_string(),
    };
    let again = plugin.retry_after_seconds.map(|seconds| {
        let seconds = plural(seconds, "second", "seconds");
        format!(" (try again after {seconds})")
    });
    format!("unavailable, {why}{}", again.unwrap_or_default())
}

/// A line for each discovery plugin: where it stood when last asked, which is as old
/// as what it adds to an answer. Nothing where there is none.
fn standing(plugins: &[Standing]) -> String {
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
            said.extend(plugin.reason.map(|why| unavailable(plugin, why, *answered)));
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

fn prune(document: &TestPrune) -> String {
    let what = format!(
        "{} and {}, {}",
        plural(document.suites, "suite run", "suite runs"),
        plural(document.runs, "lint run", "lint runs"),
        size(document.bytes)
    );
    match document.applied {
        PruneMode::Applied => format!("Removed {what}.\n"),
        PruneMode::Counted => format!("Would remove {what}. Give --yes to remove them.\n"),
    }
}
