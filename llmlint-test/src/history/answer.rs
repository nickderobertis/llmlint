//! Answering questions about past suite runs: each document from what the
//! [`Origin`] gives. Pure over that seam.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::origin::{CaseSummary, Home, LintAnswer, Origin, Recorded, Summary};
use super::query::{
    AsExpected, CaseOfSuite, CaseQuery, CaseSort, CasesQuery, Cursor, Dates, Ended,
    EvaluationsQuery, Page, RepositorySelector, RuleSelector, SessionId, SortKey, SuiteSort,
    SuitesQuery, TimeSort, Window,
};
use crate::documents::{
    sortable, CaseResult, CaseRow, CaseRun, CaseRunInSuite, Counts, Digest, DiscoveredBy, LintPart,
    LintUnavailable, LlmlintConversation, LlmlintDiff, LlmlintRun, Outcome, PageCursor, RecentCase,
    RuleId, RuleRef, RuleVersion, SchemaVersion, SuiteId, SuiteRow, TestCase, TestCases,
    TestEvaluation, TestEvaluations, TestLint, TestSuite, TestSuites, Timestamp,
};
use crate::error::{Error, Result};
use crate::names::{CaseName, RuleName};

/// How many of a case's newest runs `recent` holds.
const RECENT: usize = 20;

/// The dates an answer covers: a cursor's, else those asked for, else from
/// `default_since` on.
fn window(
    dates: &Dates,
    page: &Page,
    default_since: Option<&Timestamp>,
) -> Result<(Window, Option<SortKey>)> {
    if let Some(cursor) = &page.cursor {
        let cursor = Cursor::decode(cursor)?;
        return Ok((cursor.window, Some(cursor.last)));
    }
    let window = if dates.given() {
        Window {
            since: dates.since.as_ref().map(|at| at.start().clone()),
            until: dates.until.clone(),
        }
    } else {
        Window {
            since: default_since.cloned(),
            until: None,
        }
    };
    Ok((window, None))
}

/// One page of a list.
struct Paged<T> {
    rows: Vec<T>,
    next_cursor: Option<PageCursor>,
    total: u64,
}

/// The page of `rows` after the place `after`, in the order of their places.
fn paged<T>(
    mut rows: Vec<(SortKey, T)>,
    page: &Page,
    window: &Window,
    after: Option<SortKey>,
) -> Result<Paged<T>> {
    let total = rows.len() as u64;
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let start = after.map_or(0, |last| rows.partition_point(|(place, _)| *place <= last));
    let mut rest = rows.split_off(start);
    let more = rest.len() > page.limit();
    rest.truncate(page.limit());
    let next_cursor = match rest.last() {
        Some((last, _)) if more => Some(
            Cursor {
                window: window.clone(),
                last: last.clone(),
            }
            .encode()?,
        ),
        _ => None,
    };
    Ok(Paged {
        rows: rest.into_iter().map(|(_, row)| row).collect(),
        next_cursor,
        total,
    })
}

/// `text`, or a text that sorts the opposite way.
fn directed(text: &str, reversed: bool) -> String {
    if !reversed {
        return text.to_string();
    }
    // A closing character above every complement keeps a longer text before its
    // own prefix.
    text.bytes()
        .map(|b| format!("{:02x}", 255 - b))
        .chain(["g".to_string()])
        .collect()
}

/// A place in an order by time: `at`, then the suite run, then the case in it.
fn place(rank: i64, row: &SuiteRow, case: usize, newest_first: bool) -> SortKey {
    SortKey {
        rank,
        moment: directed(sortable(&row.started), newest_first),
        id: directed(&format!("{}~{case:06}", row.id.as_str()), newest_first),
    }
}

/// Text to find, in any letter case.
struct Search(Option<String>);

impl Search {
    fn new(text: &Option<String>) -> Self {
        Search(
            text.as_ref()
                .filter(|text| !text.is_empty())
                .map(|text| text.to_lowercase()),
        )
    }

    fn found_in<'a>(&self, mut texts: impl Iterator<Item = &'a str>) -> bool {
        self.0
            .as_ref()
            .is_none_or(|wanted| texts.any(|text| text.to_lowercase().contains(wanted)))
    }
}

fn texts_of_case(case: &CaseSummary) -> impl Iterator<Item = &str> {
    [&*case.name, &*case.commit]
        .into_iter()
        .chain(case.subject.as_deref())
}

fn expects(suite: &Summary, case: &CaseSummary, rules: &[RuleSelector]) -> bool {
    rules.is_empty()
        || case
            .expects
            .iter()
            .filter_map(|rule| suite.rules.get(*rule))
            .any(|(id, name)| rules.iter().any(|asked| asked.selects(id.as_ref(), name)))
}

fn unexpected(row: &SuiteRow) -> u64 {
    row.case_count.saturating_sub(row.passed_count)
}

/// Whether the cases of `suite` that `rule` and `ended.status` pick answer to
/// `ended.as_expected`.
fn holds_such_cases(suite: &Summary, rule: &[RuleSelector], ended: &Ended) -> bool {
    let picked: Vec<&CaseSummary> = suite
        .cases
        .iter()
        .filter(|case| ended.has_status(&case.status) && expects(suite, case, rule))
        .collect();
    if picked.is_empty() && !(rule.is_empty() && ended.status.is_empty()) {
        return false;
    }
    let all = picked.iter().all(|c| c.passed == CaseResult::AsExpected);
    ended
        .as_expected
        .is_none_or(|asked| (asked == AsExpected::Yes) == all)
}

/// `test-suites`.
pub(crate) fn suites(
    origin: &dyn Origin,
    query: &SuitesQuery,
    since: &Timestamp,
) -> Result<TestSuites> {
    let (window, after) = window(&query.dates, &query.page, Some(since))?;
    let search = Search::new(&query.search);
    let all = origin.summaries()?;
    let rows = all
        .iter()
        .filter(|suite| {
            let row = &suite.row;
            let labels: Vec<String> = row
                .harness_labels
                .iter()
                .map(|(key, value)| format!("{}={}", key.as_str(), value.as_str()))
                .collect();
            let own = std::iter::once(row.id.as_str())
                .chain(row.repository.as_ref().map(|r| r.as_str()))
                .chain(row.directory.as_ref().map(|d| d.as_str()))
                .chain(labels.iter().map(String::as_str))
                .chain(suite.cases.iter().flat_map(texts_of_case));
            window.covers(&row.started)
                && query.repositories.takes(row)
                && holds_such_cases(suite, &query.rule, &query.ended)
                && search.found_in(own)
        })
        .map(|suite| {
            let rank = match query.sort {
                SuiteSort::Unexpected => -(unexpected(&suite.row) as i64),
                SuiteSort::Newest | SuiteSort::Oldest => 0,
            };
            let newest_first = query.sort != SuiteSort::Oldest;
            (place(rank, &suite.row, 0, newest_first), &suite.row)
        })
        .collect();
    let page = paged(rows, &query.page, &window, after)?;
    Ok(TestSuites {
        schema_version: SchemaVersion,
        discovery: origin.discovery(),
        rows: page.rows.into_iter().cloned().collect(),
        next_cursor: page.next_cursor,
        total: page.total,
    })
}

fn no_suite(id: &SuiteId) -> Error {
    Error::Usage(format!(
        "no suite run {:?} is kept; list them with `llmlint-test history suites`",
        id.as_str()
    ))
}

/// `test-suite`.
pub(crate) fn suite(origin: &dyn Origin, id: &SuiteId) -> Result<TestSuite> {
    Ok(origin.suite(id)?.ok_or_else(|| no_suite(id))?.suite)
}

/// Another llmlint-test can prune while this one answers.
fn removed_meanwhile(id: &SuiteId) -> Error {
    Error::Usage(format!(
        "suite run {:?} was removed while it was read; ask again",
        id.as_str()
    ))
}

/// Reads whole suite runs, each once.
struct Whole<'a> {
    origin: &'a dyn Origin,
    read: BTreeMap<SuiteId, Recorded>,
}

impl<'a> Whole<'a> {
    fn new(origin: &'a dyn Origin) -> Self {
        Whole {
            origin,
            read: BTreeMap::new(),
        }
    }

    fn suite(&mut self, id: &SuiteId) -> Result<&Recorded> {
        if !self.read.contains_key(id) {
            let recorded = self.origin.suite(id)?;
            let recorded = recorded.ok_or_else(|| removed_meanwhile(id))?;
            self.read.insert(id.clone(), recorded);
        }
        Ok(&self.read[id])
    }

    fn case(&mut self, (suite, at): RunOfCase) -> Result<&CaseRun> {
        let id = &suite.row.id;
        let case = self.suite(id)?.suite.cases.get(at);
        case.ok_or_else(|| removed_meanwhile(id))
    }

    fn evaluation(
        &mut self,
        (suite, at): RunOfCase,
        rule: &Rule,
    ) -> Result<Option<&TestEvaluation>> {
        let case = &suite.cases[at].name;
        let recorded = self.suite(&suite.row.id)?;
        let is_it = |known: &RuleRef| rule.is(known.id.as_ref(), &known.name);
        Ok(recorded
            .evaluations
            .iter()
            .find(|(at, e)| e.case == *case && recorded.rules.get(*at).is_some_and(is_it))
            .map(|(_, evaluation)| evaluation))
    }
}

/// One run of a case: its suite run, and its place there.
type RunOfCase<'a> = (&'a Summary, usize);

fn of<'a>((suite, at): RunOfCase<'a>) -> &'a CaseSummary {
    &suite.cases[at]
}

/// Every case, with its runs `takes` lets through, newest first.
fn by_case<'a>(
    all: &'a [Summary],
    takes: impl Fn(&Summary) -> bool,
) -> BTreeMap<(Home, &'a CaseName), Vec<RunOfCase<'a>>> {
    let mut cases: BTreeMap<_, Vec<RunOfCase>> = BTreeMap::new();
    for suite in all.iter().filter(|suite| takes(suite)) {
        let home = Home::of(&suite.row);
        for (at, case) in suite.cases.iter().enumerate() {
            let runs = cases.entry((home.clone(), &case.name)).or_default();
            runs.push((suite, at));
        }
    }
    cases
}

/// The row of the case whose runs, newest first, are `runs`.
fn case_row(runs: &[RunOfCase], whole: &mut Whole) -> Result<CaseRow> {
    let newest = runs[0];
    let mut rules: Vec<RuleRef> = Vec::new();
    for expectation in &whole.case(newest)?.expectations {
        if !rules
            .iter()
            .any(|r| (&r.id, &r.name) == (&expectation.rule.id, &expectation.rule.name))
        {
            rules.push(expectation.rule.clone());
        }
    }
    let case = of(newest);
    Ok(CaseRow {
        name: case.name.clone(),
        repository: newest.0.row.repository.clone(),
        subject: case.subject.clone(),
        commit: case.commit.clone(),
        base: case.base.clone(),
        pull_request: case.pull_request,
        url: case.url.clone(),
        rules,
        status: case.status.clone(),
        passed: case.passed,
        last_run: newest.0.row.started.clone(),
        recent: runs
            .iter()
            .take(RECENT)
            .rev()
            .map(|run| RecentCase {
                suite: run.0.row.id.clone(),
                timestamp: run.0.row.started.clone(),
                status: of(*run).status.clone(),
                passed: of(*run).passed,
            })
            .collect(),
    })
}

/// `test-cases`.
pub(crate) fn cases(origin: &dyn Origin, query: &CasesQuery) -> Result<TestCases> {
    // Without dates every case ever run is listed.
    let (window, after) = window(&query.dates, &query.page, None)?;
    let search = Search::new(&query.search);
    let all = origin.summaries()?;
    let found = by_case(&all, |suite| {
        window.covers(&suite.row.started) && query.repositories.takes(&suite.row)
    });
    let rows = found
        .values()
        .filter(|runs| {
            let (suite, case) = (runs[0].0, of(runs[0]));
            let repository = suite.row.repository.as_ref().map(|r| r.as_str());
            query.ended.takes(&case.status, case.passed)
                && expects(suite, case, &query.rule)
                && search.found_in(texts_of_case(case).chain(repository))
        })
        .map(|runs| {
            let (suite, at) = runs[0];
            let case = of(runs[0]);
            let rank = match query.sort {
                CaseSort::Unexpected => i64::from(case.passed == CaseResult::AsExpected),
                CaseSort::Newest | CaseSort::Oldest | CaseSort::Name => 0,
            };
            let mut place = place(rank, &suite.row, at, query.sort != CaseSort::Oldest);
            if query.sort == CaseSort::Name {
                place.moment = case.name.to_string();
            }
            (place, runs)
        })
        .collect();
    let page = paged(rows, &query.page, &window, after)?;
    let mut whole = Whole::new(origin);
    Ok(TestCases {
        schema_version: SchemaVersion,
        discovery: origin.discovery(),
        rows: page
            .rows
            .into_iter()
            .map(|runs| case_row(runs, &mut whole))
            .collect::<Result<_>>()?,
        next_cursor: page.next_cursor,
        total: page.total,
    })
}

/// `test-case`.
pub(crate) fn case(origin: &dyn Origin, query: &CaseQuery, since: &Timestamp) -> Result<TestCase> {
    let (window, after) = window(&query.dates, &query.page, Some(since))?;
    let all = origin.summaries()?;
    let mut found = by_case(&all, |suite| {
        let row = &suite.row;
        query
            .repository
            .as_ref()
            .is_none_or(|r| r.selects(row.repository.as_ref(), row.directory.as_ref()))
    });
    found.retain(|(_, name), _| **name == query.name);
    let runs = match found.len() {
        1 => found.into_values().next().unwrap_or_default(),
        0 => {
            return Err(Error::Usage(format!(
                "no case {:?} was ever run{}; list them with `llmlint-test history cases`",
                &*query.name,
                in_repository(query.repository.as_ref())
            )))
        }
        count => {
            let homes: Vec<String> = found
                .values()
                .map(|runs| {
                    let row = &runs[0].0.row;
                    let hosted = row.repository.as_ref().map(|r| r.as_str());
                    let home = hosted
                        .or(row.directory.as_ref().map(|d| d.as_str()))
                        .unwrap_or("a repository never recorded");
                    match &row.discovered_by {
                        // Two machines can have one directory.
                        DiscoveredBy::Plugin(name) if hosted.is_none() => {
                            format!("{home} (--discovered-by {})", name.as_str())
                        }
                        _ => home.to_string(),
                    }
                })
                .collect();
            return Err(Error::Usage(format!(
                "{count} repositories have a case {:?}; name one with --repository:\n  {}",
                &*query.name,
                homes.join("\n  ")
            )));
        }
    };
    let mut whole = Whole::new(origin);
    let row = case_row(&runs, &mut whole)?;
    let rows = runs
        .iter()
        .filter(|run| {
            let case = of(**run);
            window.covers(&run.0.row.started) && query.ended.takes(&case.status, case.passed)
        })
        .map(|run| {
            let newest_first = query.sort == TimeSort::Newest;
            (place(0, &run.0.row, run.1, newest_first), *run)
        })
        .collect();
    let page = paged(rows, &query.page, &window, after)?;
    Ok(TestCase {
        schema_version: SchemaVersion,
        discovery: origin.discovery(),
        row,
        runs: page
            .rows
            .into_iter()
            .map(|run| {
                Ok(CaseRunInSuite {
                    suite: run.0.row.id.clone(),
                    timestamp: run.0.row.started.clone(),
                    run: whole.case(run)?.clone(),
                })
            })
            .collect::<Result<_>>()?,
        next_cursor: page.next_cursor,
        total: page.total,
    })
}

fn in_repository(repository: Option<&RepositorySelector>) -> String {
    repository.map_or_else(String::new, |r| format!(" in {r}"))
}

/// One rule: by its id, or by its name where no config declared it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Rule {
    Declared(RuleId),
    Undeclared(RuleName),
}

impl Rule {
    fn is(&self, id: Option<&RuleId>, name: &RuleName) -> bool {
        match self {
            Rule::Declared(own) => id == Some(own),
            Rule::Undeclared(own) => id.is_none() && own == name,
        }
    }

    /// The one rule `asked` names among those the suite runs hold.
    fn resolve(all: &[Summary], asked: &RuleSelector) -> Result<Rule> {
        let mut found: Vec<Rule> = Vec::new();
        for (id, name) in all.iter().flat_map(|suite| &suite.rules) {
            if asked.selects(id.as_ref(), name) {
                let rule = match id {
                    Some(id) => Rule::Declared(id.clone()),
                    None => Rule::Undeclared(name.clone()),
                };
                if !found.contains(&rule) {
                    found.push(rule);
                }
            }
        }
        if found.iter().any(|rule| matches!(rule, Rule::Declared(_))) {
            found.retain(|rule| matches!(rule, Rule::Declared(_)));
        }
        if found.len() > 1 {
            let mut ids: Vec<&str> = found
                .iter()
                .map(|rule| match rule {
                    Rule::Declared(id) => id.as_str(),
                    Rule::Undeclared(name) => name,
                })
                .collect();
            ids.sort_unstable();
            return Err(Error::Usage(format!(
                "{} rules are named `{asked}`; ask for one by its id:\n  {}",
                ids.len(),
                ids.join("\n  ")
            )));
        }
        found.pop().ok_or_else(|| {
            Error::Usage(format!(
                "no test kept expects anything of a rule `{asked}` or judged one; \
                 `llmlint-test history cases` lists the cases and their rules"
            ))
        })
    }
}

/// One wording of a rule, and the first and last suite run it was judged in.
struct Worded<'a> {
    digest: &'a Digest,
    first: &'a Summary,
    last: &'a Summary,
}

fn count(counts: &mut Counts, outcome: Outcome) {
    *match outcome {
        Outcome::Pass => &mut counts.pass,
        Outcome::Fail => &mut counts.fail,
        Outcome::NotRelevant => &mut counts.not_relevant,
        Outcome::Skipped => &mut counts.skipped,
        Outcome::Ignored => &mut counts.ignored,
        Outcome::Errored => &mut counts.errored,
    } += 1;
}

/// `test-evaluations`.
pub(crate) fn evaluations(
    origin: &dyn Origin,
    query: &EvaluationsQuery,
    since: &Timestamp,
) -> Result<TestEvaluations> {
    let (window, after) = window(&query.dates, &query.page, Some(since))?;
    let search = Search::new(&query.search);
    let all = origin.summaries()?;
    let rule = Rule::resolve(&all, &query.rule)?;
    let mut whole = Whole::new(origin);
    let mut newest: Option<&Summary> = None;
    let mut wordings: Vec<Worded> = Vec::new();
    let mut counts = Counts::default();
    let mut rows: Vec<(SortKey, RunOfCase)> = Vec::new();
    for suite in &all {
        let Some(number) = suite
            .rules
            .iter()
            .position(|(id, name)| rule.is(id.as_ref(), name))
        else {
            continue;
        };
        newest.get_or_insert(suite);
        for (at, case) in suite.cases.iter().enumerate() {
            let judged = case.judged.iter().find(|(rule, ..)| *rule == number);
            let Some((_, outcome, wording)) = judged else {
                continue;
            };
            if let Some(digest) = wording.and_then(|at| suite.wordings.get(at)) {
                match wordings.iter_mut().find(|known| known.digest == digest) {
                    Some(known) => known.first = suite,
                    None => wordings.push(Worded {
                        digest,
                        first: suite,
                        last: suite,
                    }),
                }
            }
            if !(window.covers(&suite.row.started)
                && query.repositories.takes(&suite.row)
                && query.ended.takes(&case.status, case.passed))
            {
                continue;
            }
            if search.0.is_some() {
                let told = whole.evaluation((suite, at), &rule)?;
                let repository = suite.row.repository.as_ref().map(|r| r.as_str());
                let texts = texts_of_case(case)
                    .chain(repository)
                    .chain(told.into_iter().flat_map(said));
                if !search.found_in(texts) {
                    continue;
                }
            }
            count(&mut counts, *outcome);
            let newest_first = query.sort == TimeSort::Newest;
            rows.push((place(0, &suite.row, at, newest_first), (suite, at)));
        }
    }

    let named = match newest {
        Some(suite) => {
            let recorded = whole.suite(&suite.row.id)?;
            let expected = recorded.suite.cases.iter().flat_map(|c| &c.expectations);
            let known = recorded.rules.iter().chain(expected.map(|e| &e.rule));
            known
                .into_iter()
                .find(|known| rule.is(known.id.as_ref(), &known.name))
                .cloned()
        }
        None => None,
    };
    let named = named.ok_or_else(|| {
        Error::Usage(format!(
            "the suite runs that hold rule `{}` were removed while they were read; ask again",
            query.rule
        ))
    })?;
    // Newest first is by when each began: two wordings can be in use at once.
    wordings.sort_by_key(|w| Reverse((w.first.row.started.clone(), w.first.row.id.clone())));
    let mut versions = Vec::with_capacity(wordings.len());
    for worded in wordings {
        let recorded = whole.suite(&worded.last.row.id)?;
        let text = recorded.wordings.iter().find(|(at, digest, _)| {
            let known = recorded.rules.get(*at);
            digest == worded.digest && known.is_some_and(|k| rule.is(k.id.as_ref(), &k.name))
        });
        if let Some((_, _, description)) = text {
            versions.push(RuleVersion {
                digest: worded.digest.clone(),
                description: description.clone(),
                first_seen: worded.first.row.started.clone(),
                last_seen: worded.last.row.started.clone(),
            });
        }
    }
    let page = paged(rows, &query.page, &window, after)?;
    let mut evaluations = Vec::with_capacity(page.rows.len());
    for run in page.rows {
        evaluations.extend(whole.evaluation(run, &rule)?.cloned());
    }
    Ok(TestEvaluations {
        schema_version: SchemaVersion,
        discovery: origin.discovery(),
        rule: named,
        versions,
        counts,
        evaluations,
        next_cursor: page.next_cursor,
        total: page.total,
    })
}

/// Every text of an evaluation a search looks in.
fn said(evaluation: &TestEvaluation) -> impl Iterator<Item = &str> {
    let violations = evaluation.violations.iter().flat_map(|v| {
        let file = v.file.as_ref().map(|f| f.as_str());
        file.into_iter().chain(v.message.as_deref())
    });
    evaluation
        .files
        .iter()
        .map(|file| file.as_str())
        .chain(evaluation.rationale.as_deref())
        .chain(violations)
}

/// The case whose lint run was judged in `session`, the newest where several were.
pub(crate) fn case_of_session(origin: &dyn Origin, session: &SessionId) -> Result<CaseOfSuite> {
    for suite in origin.summaries()? {
        if let Some(case) = suite.cases.iter().find(|c| c.sessions.contains(session)) {
            return Ok(CaseOfSuite {
                suite: suite.row.id.clone(),
                case: case.name.clone(),
            });
        }
    }
    Err(Error::Usage(format!(
        "no kept lint run was judged in the oneharness session {:?}",
        session.as_str()
    )))
}

/// `test-lint`.
pub(crate) fn lint(
    origin: &dyn Origin,
    asked: &CaseOfSuite,
    what: LintPart,
    index: Option<u32>,
) -> Result<TestLint> {
    let suite = suite(origin, &asked.suite)?;
    let case = suite
        .cases
        .iter()
        .find(|case| case.name == asked.case)
        .ok_or_else(|| {
            Error::Usage(format!(
                "suite run {:?} ran no case {:?}; `llmlint-test history suite {}` lists those it \
                 ran",
                asked.suite.as_str(),
                &*asked.case,
                asked.suite.as_str()
            ))
        })?;
    let mut document = TestLint {
        schema_version: SchemaVersion,
        suite: asked.suite.clone(),
        case: asked.case.clone(),
        what,
        run: None,
        diff: None,
        conversation: None,
        unavailable: None,
        needs: None,
    };
    if case.lint_run.is_none() {
        document.unavailable = Some(LintUnavailable::NoLintRun);
        return Ok(document);
    }
    let conversations = case.conversations.len();
    if index.is_some_and(|index| index as usize >= conversations) {
        return Err(Error::Usage(match conversations {
            0 => format!("the lint run of case {:?} has no conversation", &*case.name),
            count => format!(
                "the lint run of case {:?} has {count} conversation(s), numbered from 0 to {}",
                &*case.name,
                count - 1
            ),
        }));
    }
    match origin.lint(&asked.suite, &asked.case, what, index)? {
        LintAnswer::Document(told) => match what {
            LintPart::Run => document.run = Some(LlmlintRun(told)),
            LintPart::Diff => document.diff = Some(LlmlintDiff(told)),
            LintPart::Conversation => document.conversation = Some(LlmlintConversation(told)),
        },
        LintAnswer::Unavailable(why, needs) => {
            document.unavailable = Some(why);
            document.needs = needs;
        }
    }
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::Discovery;

    /// A history whose one suite run is pruned between its list and its record.
    struct Pruned(Summary);

    impl Origin for Pruned {
        fn discovery(&self) -> Vec<Discovery> {
            Vec::new()
        }

        fn summaries(&self) -> Result<Vec<Summary>> {
            Ok(vec![self.0.clone()])
        }

        fn suite(&self, _: &SuiteId) -> Result<Option<Recorded>> {
            Ok(None)
        }

        fn lint(
            &self,
            _: &SuiteId,
            _: &CaseName,
            _: LintPart,
            _: Option<u32>,
        ) -> Result<LintAnswer> {
            Ok(LintAnswer::Unavailable(LintUnavailable::Missing, None))
        }
    }

    /// Through the seam, since a journey could not place another process's prune
    /// inside the milliseconds one answer takes.
    #[test]
    fn a_suite_run_pruned_while_it_is_read_is_said_to_be() {
        let suite: TestSuite = serde_json::from_str(include_str!(
            "../../tests/fixtures/history_documents/test-suite.json"
        ))
        .unwrap();
        let recorded = Recorded::of(&suite, &[], &[]);
        let history = Pruned(Summary::of(&recorded, &BTreeMap::new()));
        let error = cases(&history, &CasesQuery::default()).unwrap_err();
        assert!(
            error.to_string().contains("was removed while it was read"),
            "{error}"
        );
    }
}
