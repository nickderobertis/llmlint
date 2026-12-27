//! Answering questions about history: each document from what the [`Origin`]
//! gives. Pure over that seam; addresses are filled afterwards.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use super::documents::{
    Counts, Digest, Evaluation, HistoryList, HistoryOverview, HistoryRule, HistoryRules,
    HistoryRun, Outcome, PageCursor, RecentEvaluation, RepositoryId, RepositoryOverview,
    RuleDefinition, RuleId, RuleOutcome, RuleRow, RuleSet, RuleVersion, RunId, RunRow,
    SchemaVersion, SourceCounts, Timestamp, Totals,
};
use super::origin::{count, Declaration, Declared, Home, Origin, Summary};
use super::query::{
    Cursor, EvaluationSort, Filters, Page, RuleQuery, RuleSelector, RuleSort, RulesQuery, RunSort,
    RunsQuery, SortKey, Window,
};
use crate::errors::{Error, Result};

/// How many of a rule's newest outcomes `recent` holds.
const RECENT: usize = 20;

/// The dates an answer covers: a cursor's, else those asked for, else from
/// `default_since` on.
fn window(
    filters: &Filters,
    page: &Page,
    default_since: &Timestamp,
) -> Result<(Window, Option<SortKey>)> {
    if let Some(cursor) = &page.cursor {
        let cursor = Cursor::decode(cursor)?;
        return Ok((cursor.window, Some(cursor.last)));
    }
    let window = if dated(filters) {
        Window {
            since: filters.since.as_ref().map(|at| at.start().clone()),
            until: filters.until.clone(),
        }
    } else {
        Window {
            since: Some(default_since.clone()),
            until: None,
        }
    };
    Ok((window, None))
}

fn dated(filters: &Filters) -> bool {
    filters.since.is_some() || filters.until.is_some()
}

/// One page of `rows`, in the order of their places, and the cursor of the next.
fn page<T>(
    mut rows: Vec<(SortKey, T)>,
    page: &Page,
    window: &Window,
    after: Option<SortKey>,
) -> Result<(Vec<T>, Option<PageCursor>, u64)> {
    let total = rows.len() as u64;
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    let start = after.map_or(0, |last| rows.partition_point(|(place, _)| *place <= last));
    let mut rest = rows.split_off(start);
    let more = rest.len() > page.limit();
    rest.truncate(page.limit());
    let next = match rest.last() {
        Some((last, _)) if more => Some(
            Cursor {
                window: window.clone(),
                last: last.clone(),
            }
            .encode()?,
        ),
        _ => None,
    };
    Ok((rest.into_iter().map(|(_, row)| row).collect(), next, total))
}

/// A place in an order by time, newest first or oldest first.
fn place(rank: i64, summary: &Summary, newest_first: bool) -> SortKey {
    SortKey {
        rank,
        moment: directed(summary.row.timestamp.sortable(), newest_first),
        id: directed(summary.row.id.as_str(), newest_first),
    }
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

/// The run-level half of `filters`, dates aside.
struct RunFilter<'a> {
    filters: &'a Filters,
    search: Option<String>,
}

impl<'a> RunFilter<'a> {
    /// `search` says whether the text searched for is one of the run's own.
    fn new(filters: &'a Filters, search: bool) -> Self {
        RunFilter {
            filters,
            search: filters
                .search
                .as_ref()
                .filter(|_| search)
                .map(|text| text.to_lowercase()),
        }
    }

    fn takes(&self, run: &Summary) -> bool {
        let (f, row) = (self.filters, &run.row);
        (f.repositories.is_empty()
            || row
                .repository
                .as_ref()
                .is_some_and(|r| f.repositories.contains(r)))
            && f.labels.iter().all(|label| {
                labels_of(row).any(|(key, value)| key == label.key() && value == label.value())
            })
            && f.session.as_ref().is_none_or(|asked| {
                run.sessions.contains(asked)
                    || run.records.iter().any(|r| r.as_str() == asked.as_str())
            })
            && self
                .search
                .as_ref()
                .is_none_or(|text| holds(row, text) || evaluated_name_holds(run, text))
    }
}

impl RunFilter<'_> {
    /// Whether a rule set no run is needed for is asked for: it has no labels, no
    /// session and no outcome.
    fn takes_set(&self, set: &RuleSet) -> bool {
        let f = self.filters;
        (f.repositories.is_empty()
            || set
                .repository
                .as_ref()
                .is_some_and(|r| f.repositories.contains(r)))
            && f.labels.is_empty()
            && f.session.is_none()
            && f.outcomes.is_empty()
            && self.search.as_ref().is_none_or(|text| {
                let has = |value: &str| value.to_lowercase().contains(text);
                set.repository.as_ref().is_some_and(|r| has(r.as_str()))
                    || set.rules.iter().any(|rule| has(rule.id.name()))
            })
    }
}

/// The labels of a run, and of the harness's own history of it.
fn labels_of(row: &RunRow) -> impl Iterator<Item = (&str, &str)> {
    row.labels
        .iter()
        .chain(&row.harness_labels)
        .map(|(key, value)| (key.as_str(), value.as_str()))
}

/// Whether a run's own facts hold `text`, given in lower case.
fn holds(row: &RunRow, text: &str) -> bool {
    let has = |value: &str| value.to_lowercase().contains(text);
    has(row.id.as_str())
        || row.repository.as_ref().is_some_and(|r| has(r.as_str()))
        || row.directory.as_ref().is_some_and(|d| has(d.as_str()))
        || labels_of(row).any(|(key, value)| has(&format!("{key}={value}")))
        || row
            .diff
            .as_ref()
            .is_some_and(|diff| diff.files.iter().any(|file| has(file.path.as_str())))
}

/// Whether a rule the run evaluated has `text`, given in lower case, in its name.
fn evaluated_name_holds(run: &Summary, text: &str) -> bool {
    run.declared
        .rules
        .iter()
        .zip(&run.outcomes)
        .any(|((id, _), outcome)| outcome.is_some() && id.name().to_lowercase().contains(text))
}

/// Every rule the runs and the rule sets declare, numbered once however many share
/// it, and which of them `filters` takes.
struct Rules {
    ids: Vec<RuleId>,
    numbers: HashMap<RuleId, usize>,
    taken: Vec<bool>,
    lists: HashMap<*const Declared, Vec<usize>>,
    /// The rules of each rule set, in its order.
    sets: Vec<Vec<usize>>,
}

impl Rules {
    fn of(runs: &[Summary], declarations: &[Declaration], filters: &Filters) -> Self {
        let mut rules = Rules {
            ids: Vec::new(),
            numbers: HashMap::new(),
            taken: Vec::new(),
            lists: HashMap::new(),
            sets: Vec::new(),
        };
        for run in runs {
            let key = Arc::as_ptr(&run.declared);
            if rules.lists.contains_key(&key) {
                continue;
            }
            let list = run
                .declared
                .rules
                .iter()
                .map(|(id, _)| rules.number(id, filters))
                .collect();
            rules.lists.insert(key, list);
        }
        for Declaration { set, .. } in declarations {
            let list = set.rules.iter().map(|r| rules.number(&r.id, filters));
            let list = list.collect();
            rules.sets.push(list);
        }
        rules
    }

    fn number(&mut self, id: &RuleId, filters: &Filters) -> usize {
        if let Some(number) = self.numbers.get(id) {
            return *number;
        }
        let number = self.ids.len();
        self.ids.push(id.clone());
        self.numbers.insert(id.clone(), number);
        self.taken.push(
            (filters.rules.is_empty() || filters.rules.iter().any(|r| r.selects(id)))
                && (filters.sources.is_empty()
                    || filters.sources.iter().any(|s| s.as_str() == id.source())),
        );
        number
    }

    fn list(&self, run: &Summary) -> &[usize] {
        &self.lists[&Arc::as_ptr(&run.declared)]
    }

    /// Each evaluation of a run that `filters` takes: the rule's number and how it
    /// came out.
    fn evaluations<'a>(
        &'a self,
        run: &'a Summary,
        filters: &'a Filters,
    ) -> impl Iterator<Item = (usize, Outcome)> + 'a {
        self.list(run)
            .iter()
            .zip(&run.outcomes)
            .filter_map(|(rule, outcome)| Some((*rule, (*outcome)?)))
            .filter(|(rule, outcome)| {
                self.taken[*rule]
                    && (filters.outcomes.is_empty() || filters.outcomes.contains(outcome))
            })
    }
}

/// Whether `filters` narrows by rule or outcome, so that a run must hold a match.
fn by_evaluation(filters: &Filters) -> bool {
    !(filters.rules.is_empty() && filters.sources.is_empty() && filters.outcomes.is_empty())
}

/// `history-list`.
pub(crate) fn runs(
    origin: &dyn Origin,
    query: &RunsQuery,
    since: &Timestamp,
) -> Result<HistoryList> {
    let (window, after) = window(&query.filters, &query.page, since)?;
    let all = origin.summaries()?;
    let rules = Rules::of(&all, &[], &query.filters);
    let filter = RunFilter::new(&query.filters, true);
    let rows = all
        .iter()
        .filter(|run| window.covers(&run.row.timestamp) && filter.takes(run))
        .filter(|run| {
            !by_evaluation(&query.filters)
                || rules.evaluations(run, &query.filters).next().is_some()
        })
        .map(|run| {
            let rank = match query.sort {
                RunSort::Failed => -(run.row.counts.fail as i64),
                RunSort::Newest | RunSort::Oldest => 0,
            };
            (place(rank, run, query.sort != RunSort::Oldest), run)
        })
        .collect();
    let (rows, next_cursor, total) = page(rows, &query.page, &window, after)?;
    Ok(HistoryList {
        schema_version: SchemaVersion,
        discovery: origin.discovery(),
        rows: rows.into_iter().map(|run| run.row.clone()).collect(),
        next_cursor,
        total,
    })
}

/// What a set of runs adds up to, as each is added newest first.
#[derive(Default)]
struct Tally {
    runs: u64,
    evaluated: HashSet<usize>,
    failing: u64,
}

impl Tally {
    fn add(&mut self, evaluations: impl Iterator<Item = (usize, Outcome)>) {
        self.runs += 1;
        for (rule, outcome) in evaluations {
            // The first seen is the rule's latest.
            if self.evaluated.insert(rule) && outcome == Outcome::Fail {
                self.failing += 1;
            }
        }
    }

    fn totals(&self) -> Totals {
        Totals {
            runs: self.runs,
            rules: self.evaluated.len() as u64,
            failing_rules: self.failing,
        }
    }
}

/// `history-overview`.
pub(crate) fn overview(
    origin: &dyn Origin,
    filters: &Filters,
    since: &Timestamp,
) -> Result<HistoryOverview> {
    let (window, _) = window(filters, &Page::default(), since)?;
    let all = origin.summaries()?;
    let declarations = origin.declarations()?;
    let rules = Rules::of(&all, &declarations, filters);
    let filter = RunFilter::new(filters, true);
    let mut order: Vec<&Summary> = Vec::new();
    let mut tallies: HashMap<Home, Tally> = HashMap::new();
    let mut totals = Tally::default();
    for run in all.iter().filter(|run| filter.takes(run)) {
        if by_evaluation(filters) && rules.evaluations(run, filters).next().is_none() {
            continue;
        }
        let tally = tallies.entry(Home::of(&run.row)).or_insert_with(|| {
            order.push(run);
            Tally::default()
        });
        if window.covers(&run.row.timestamp) {
            tally.add(rules.evaluations(run, filters));
            totals.add(rules.evaluations(run, filters));
        }
    }
    // A repository known only by its rules has no run to show.
    let mut unjudged: Vec<&RepositoryId> = Vec::new();
    for (Declaration { set, .. }, list) in declarations.iter().zip(&rules.sets) {
        let Some(repository) = &set.repository else {
            continue;
        };
        let known = unjudged.contains(&repository)
            || tallies.contains_key(&Home::Repository(repository.clone()));
        if !known && filter.takes_set(set) && list.iter().any(|rule| rules.taken[*rule]) {
            unjudged.push(repository);
        }
    }
    let repositories = order
        .into_iter()
        .map(|latest| {
            let row = &latest.row;
            RepositoryOverview {
                repository: row.repository.clone(),
                directory: row.directory.clone(),
                totals: tallies[&Home::of(row)].totals(),
                last_run: Some(row.timestamp.clone()),
            }
        })
        .chain(unjudged.into_iter().map(|repository| RepositoryOverview {
            repository: Some(repository.clone()),
            directory: None,
            totals: Tally::default().totals(),
            last_run: None,
        }))
        .collect();
    Ok(HistoryOverview {
        schema_version: SchemaVersion,
        discovery: origin.discovery(),
        repositories,
        totals: totals.totals(),
    })
}

/// Reads whole runs, each once.
struct Whole<'a> {
    origin: &'a dyn Origin,
    runs: HashMap<RunId, Option<HistoryRun>>,
}

impl<'a> Whole<'a> {
    fn new(origin: &'a dyn Origin) -> Self {
        Whole {
            origin,
            runs: HashMap::new(),
        }
    }

    fn run(&mut self, id: &RunId) -> Result<Option<&HistoryRun>> {
        if !self.runs.contains_key(id) {
            self.runs.insert(id.clone(), self.origin.run(id)?);
        }
        Ok(self.runs[id].as_ref())
    }

    /// A rule as run `id` had it.
    fn definition(&mut self, id: &RunId, rule: &RuleId) -> Result<Option<RuleDefinition>> {
        Ok(self
            .run(id)?
            .and_then(|run| run.rule_set.as_ref())
            .and_then(|set| set.rules.iter().find(|r| r.id == *rule))
            .cloned())
    }
}

/// Where a rule is as it was last seen, and its place there.
#[derive(Clone, Copy)]
enum Seen<'a> {
    /// The newest run declaring it whose rules were recorded.
    Run(&'a Summary, usize),
    /// A rule set, no run having declared it.
    Set(&'a RuleSet, usize),
}

impl Seen<'_> {
    fn place(&self) -> usize {
        match self {
            Seen::Run(_, at) | Seen::Set(_, at) => *at,
        }
    }

    /// When, which a rule set does not say.
    fn moment(&self) -> Option<(&Timestamp, &RunId)> {
        match self {
            Seen::Run(run, _) => Some(moment(run)),
            Seen::Set(..) => None,
        }
    }
}

/// What the runs say of one rule, as each is added newest first.
#[derive(Default)]
struct Fared<'a> {
    seen: Option<Seen<'a>>,
    repositories: BTreeSet<&'a RepositoryId>,
    counts: Counts,
    total: i64,
    last_evaluated: Option<&'a Timestamp>,
    last_failed: Option<&'a Timestamp>,
    recent: Vec<(&'a Summary, Outcome)>,
}

/// `history-rules`.
pub(crate) fn rules(
    origin: &dyn Origin,
    query: &RulesQuery,
    since: &Timestamp,
) -> Result<HistoryRules> {
    let filters = &query.filters;
    let (window, after) = window(filters, &query.page, since)?;
    let all = origin.summaries()?;
    let declarations = origin.declarations()?;
    let rules = Rules::of(&all, &declarations, filters);
    let filter = RunFilter::new(filters, false);
    let mut fared: Vec<Fared> = Vec::new();
    fared.resize_with(rules.ids.len(), Fared::default);
    for run in all.iter().filter(|run| filter.takes(run)) {
        for (at, rule) in rules.list(run).iter().enumerate() {
            if fared[*rule].seen.is_none() && run.declared.rules[at].1.is_some() {
                fared[*rule].seen = Some(Seen::Run(run, at));
            }
        }
        let counted = window.covers(&run.row.timestamp);
        // Only a question that names dates narrows more than its counts by them.
        let shown = counted || !dated(filters);
        for (rule, outcome) in rules.evaluations(run, filters) {
            let rule = &mut fared[rule];
            if counted {
                count(&mut rule.counts, outcome);
                rule.total += 1;
            }
            if !shown {
                continue;
            }
            rule.repositories.extend(&run.row.repository);
            rule.last_evaluated.get_or_insert(&run.row.timestamp);
            if outcome == Outcome::Fail {
                rule.last_failed.get_or_insert(&run.row.timestamp);
            }
            if rule.recent.len() < RECENT {
                rule.recent.push((run, outcome));
            }
        }
    }

    for (Declaration { set, .. }, list) in declarations.iter().zip(&rules.sets) {
        if !filter.takes_set(set) {
            continue;
        }
        for (at, rule) in list.iter().enumerate() {
            fared[*rule].seen.get_or_insert(Seen::Set(set, at));
        }
    }

    let mut whole = Whole::new(origin);
    let search = filters.search.as_ref().map(|text| text.to_lowercase());
    let mut rows: Vec<(SortKey, (usize, RuleDefinition))> = Vec::new();
    for (rule, id) in rules.ids.iter().enumerate() {
        let known = &fared[rule];
        // A rule only an older llmlint recorded has a name and no definition.
        let Some(seen) = known.seen.filter(|_| rules.taken[rule]) else {
            continue;
        };
        if !filters.outcomes.is_empty() && known.total == 0 {
            continue;
        }
        let definition = match seen {
            Seen::Run(run, _) => whole.definition(&run.row.id, id)?,
            Seen::Set(set, at) => Some(set.rules[at].clone()),
        };
        let Some(definition) = definition else {
            continue;
        };
        if search.as_ref().is_some_and(|text| {
            !id.as_str().to_lowercase().contains(text)
                && !definition.description.to_lowercase().contains(text)
        }) {
            continue;
        }
        let newest = directed(known.last_evaluated.map_or("", Timestamp::sortable), true);
        let place = match query.sort {
            RuleSort::Newest => SortKey {
                rank: 0,
                // Rules one run evaluated stay in its config's order.
                moment: format!("{newest}{:06}", seen.place()),
                id: id.as_str().to_string(),
            },
            RuleSort::Name => SortKey {
                rank: 0,
                moment: id.name().to_string(),
                id: id.as_str().to_string(),
            },
            RuleSort::Failed => SortKey {
                rank: -(known.counts.fail as i64),
                moment: newest,
                id: id.as_str().to_string(),
            },
            RuleSort::Evaluated => SortKey {
                rank: -known.total,
                moment: newest,
                id: id.as_str().to_string(),
            },
        };
        rows.push((place, (rule, definition)));
    }

    let sources = source_counts(&rows, &fared);
    let (rows, next_cursor, total) = page(rows, &query.page, &window, after)?;
    let rows = rows
        .into_iter()
        .map(|(rule, definition)| {
            let known = &fared[rule];
            RuleRow {
                definition,
                repositories: known.repositories.iter().copied().cloned().collect(),
                counts: known.counts,
                last_evaluated: known.last_evaluated.cloned(),
                last_failed: known.last_failed.cloned(),
                recent: known
                    .recent
                    .iter()
                    .rev()
                    .map(|(run, outcome)| RecentEvaluation {
                        run: run.row.id.clone(),
                        timestamp: run.row.timestamp.clone(),
                        outcome: *outcome,
                    })
                    .collect(),
            }
        })
        .collect();
    Ok(HistoryRules {
        schema_version: SchemaVersion,
        discovery: origin.discovery(),
        sources,
        rows,
        next_cursor,
        total,
    })
}

/// When a run was, and its id, which together order it among all.
fn moment(run: &Summary) -> (&Timestamp, &RunId) {
    (&run.row.timestamp, &run.row.id)
}

fn owned((at, id): (&Timestamp, &RunId)) -> (Timestamp, RunId) {
    (at.clone(), id.clone())
}

/// Each source of the listed rules, as the most recent run to use it had it, the
/// most recently used first.
fn source_counts(
    rows: &[(SortKey, (usize, RuleDefinition))],
    fared: &[Fared],
) -> Vec<SourceCounts> {
    let mut sources: BTreeMap<&str, (Seen, SourceCounts)> = BTreeMap::new();
    for (_, (rule, definition)) in rows {
        let known = &fared[*rule];
        let seen = known.seen.expect("a listed rule was seen somewhere");
        let (latest, counted) = sources
            .entry(definition.source.id.as_str())
            .or_insert_with(|| {
                let counted = SourceCounts {
                    source: definition.source.clone(),
                    rules: 0,
                    counts: Counts::default(),
                };
                (seen, counted)
            });
        if seen.moment() > latest.moment() {
            *latest = seen;
            counted.source = definition.source.clone();
        } else if seen.moment() == latest.moment() && seen.place() < latest.place() {
            *latest = seen;
        }
        counted.rules += u64::from(known.total > 0);
        let (sum, more) = (&mut counted.counts, &known.counts);
        sum.pass += more.pass;
        sum.fail += more.fail;
        sum.not_relevant += more.not_relevant;
        sum.skipped += more.skipped;
        sum.ignored += more.ignored;
        sum.errored += more.errored;
    }
    let mut sources: Vec<_> = sources.into_values().collect();
    let order = |seen: &Seen| (Reverse(seen.moment().map(owned)), seen.place());
    sources.sort_by_cached_key(|(seen, _)| order(seen));
    sources.into_iter().map(|(_, counted)| counted).collect()
}

/// The id of the one rule `asked` names.
fn resolve_rule<'a>(
    all: &'a [Summary],
    declarations: &'a [Declaration],
    asked: &RuleSelector,
) -> Result<&'a RuleId> {
    let mut found: BTreeSet<&RuleId> = BTreeSet::new();
    let mut undefined = false;
    let mut seen: HashSet<*const Declared> = HashSet::new();
    for run in all {
        if !seen.insert(Arc::as_ptr(&run.declared)) {
            continue;
        }
        for (id, digest) in run
            .declared
            .rules
            .iter()
            .filter(|(id, _)| asked.selects(id))
        {
            if digest.is_some() {
                found.insert(id);
            } else {
                undefined = true;
            }
        }
    }
    let declared = declarations.iter().flat_map(|d| &d.set.rules);
    found.extend(declared.map(|r| &r.id).filter(|id| asked.selects(id)));
    let found: Vec<&RuleId> = found.into_iter().collect();
    match found.as_slice() {
        [one] => Ok(one),
        [] if undefined => Err(Error::NotRecorded(format!(
            "rule `{asked}` is only in runs an older llmlint recorded, which kept its outcomes and \
             not its definition; list those runs with `llmlint history runs --rule {asked}`"
        ))),
        [] => Err(Error::NotRecorded(format!(
            "no recorded rule is named `{asked}`; list them with `llmlint history rules`"
        ))),
        several => Err(Error::History(format!(
            "{} rules are named `{asked}`; ask for one by its id:\n  {}",
            several.len(),
            several
                .iter()
                .map(|id| id.as_str())
                .collect::<Vec<_>>()
                .join("\n  ")
        ))),
    }
}

/// `history-rule`, and every outcome its counts cover, newest first.
pub(crate) fn rule(
    origin: &dyn Origin,
    query: &RuleQuery,
    since: &Timestamp,
) -> Result<(HistoryRule, Vec<Outcome>)> {
    let filters = &query.filters;
    let (window, after) = window(filters, &query.page, since)?;
    let all = origin.summaries()?;
    let declarations = origin.declarations()?;
    let id = resolve_rule(&all, &declarations, &query.rule)?;
    let mut positions: HashMap<*const Declared, Option<usize>> = HashMap::new();
    let mut at = |run: &Summary| {
        *positions
            .entry(Arc::as_ptr(&run.declared))
            .or_insert_with(|| run.declared.rules.iter().position(|(rule, _)| rule == id))
    };

    let mut whole = Whole::new(origin);
    let filter = RunFilter::new(filters, false);
    let search = filters.search.as_ref().map(|text| text.to_lowercase());
    // Each wording: the first run seen with it is its latest.
    let mut wordings: Vec<(&Digest, &Summary, &Summary)> = Vec::new();
    let mut latest: Option<&Summary> = None;
    let mut counts = Counts::default();
    let mut outcomes = Vec::new();
    let mut rows: Vec<(SortKey, &Summary)> = Vec::new();
    for run in &all {
        let Some(at) = at(run) else { continue };
        if let Some(digest) = run.declared.rules[at].1.as_ref() {
            latest.get_or_insert(run);
            match wordings.iter_mut().find(|(seen, ..)| *seen == digest) {
                Some((_, _, first)) => *first = run,
                None => wordings.push((digest, run, run)),
            }
        }
        let Some(outcome) = run.outcomes[at] else {
            continue;
        };
        let source = id.source();
        let taken = window.covers(&run.row.timestamp)
            && filter.takes(run)
            && (filters.outcomes.is_empty() || filters.outcomes.contains(&outcome))
            && (filters.sources.is_empty() || filters.sources.iter().any(|s| s.as_str() == source))
            && (filters.rules.is_empty() || filters.rules.iter().any(|r| r.selects(id)));
        if !taken {
            continue;
        }
        if let Some(text) = &search {
            let said = whole
                .run(&run.row.id)?
                .and_then(|run| outcome_of(run, id))
                .is_some_and(|outcome| says(outcome, text));
            if !said && !holds(&run.row, text) {
                continue;
            }
        }
        count(&mut counts, outcome);
        outcomes.push(outcome);
        rows.push((place(0, run, query.sort == EvaluationSort::Newest), run));
    }

    let gone = || {
        Error::History(format!(
            "the runs that defined {id:?} were removed while they were read; ask again"
        ))
    };
    let definition = match latest {
        Some(latest) => whole.definition(&latest.row.id, id)?,
        None => {
            let declared = declarations.iter().flat_map(|d| &d.set.rules);
            declared.into_iter().find(|rule| rule.id == *id).cloned()
        }
    };
    let definition = definition.ok_or_else(gone)?;
    // Newest first is by when each began: two wordings can be in use at once.
    wordings.sort_by_key(|(_, _, first)| Reverse(moment(first)));
    let versions = wordings
        .into_iter()
        .map(|(digest, last, first)| {
            Ok(RuleVersion {
                digest: digest.clone(),
                description: whole
                    .definition(&last.row.id, id)?
                    .ok_or_else(gone)?
                    .description,
                first_seen: first.row.timestamp.clone(),
                last_seen: last.row.timestamp.clone(),
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let (rows, next_cursor, total) = page(rows, &query.page, &window, after)?;
    let mut evaluations = Vec::with_capacity(rows.len());
    for run in rows {
        let at = at(run).expect("the run declares the rule");
        let row = run.row.clone();
        let told = whole.run(&run.row.id)?.and_then(|run| outcome_of(run, id));
        evaluations.push(Evaluation {
            run: row.id,
            timestamp: row.timestamp,
            repository: row.repository,
            diff: row.diff,
            outcome: run.outcomes[at].expect("the run evaluated the rule"),
            rationale: told.and_then(|o| o.rationale.clone()),
            violations: told.map(|o| o.violations.clone()).unwrap_or_default(),
            definition_digest: run.declared.rules[at].1.clone(),
        });
    }
    let document = HistoryRule {
        schema_version: SchemaVersion,
        discovery: origin.discovery(),
        definition,
        versions,
        counts,
        evaluations,
        next_cursor,
        total,
    };
    Ok((document, outcomes))
}

fn outcome_of<'a>(run: &'a HistoryRun, rule: &RuleId) -> Option<&'a RuleOutcome> {
    run.outcomes.iter().find(|o| o.rule_id == *rule)
}

/// Whether what a judge said of a rule holds `text`, given in lower case.
fn says(outcome: &RuleOutcome, text: &str) -> bool {
    let has = |value: &str| value.to_lowercase().contains(text);
    outcome.rationale.as_deref().is_some_and(has)
        || outcome.violations.iter().any(|v| {
            v.message.as_deref().is_some_and(has)
                || v.file.as_ref().is_some_and(|f| has(f.as_str()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reversed_text_sorts_the_other_way() {
        let mut texts = vec!["b", "a", "ab", "", "a~"];
        texts.sort_unstable();
        let mut reversed = texts.clone();
        reversed.sort_by_key(|t| directed(t, true));
        texts.reverse();
        assert_eq!(reversed, texts);
    }
}
