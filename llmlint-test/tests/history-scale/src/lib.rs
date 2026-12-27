//! A made-up history of suite runs of a chosen size, the same for one seed but for
//! its lint runs' ids and for ending now. Every name and text in it is invented.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use llmlint_test::documents::{RuleEvaluation, TestSuite, Wording};
use llmlint_test::history::History;
use serde::Deserialize;
use serde_json::{json, Value};

type Outcome<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The lint runs behind each suite run, about.
const RUNS_PER_SUITE: usize = 20;

/// How many rules a case expects something of.
const EXPECTED: usize = 3;

/// One in this many suite runs judged every rule.
const ALL_RULES_EVERY: usize = 10;

/// A small generator of repeatable numbers (SplitMix64).
struct Seeded(u64);

impl Seeded {
    /// A number below `bound`.
    fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) % bound.max(1) as u64) as usize
    }
}

#[derive(Deserialize)]
struct LintRuns {
    rows: Vec<LintRun>,
}

/// One made-up lint run.
#[derive(Deserialize)]
struct LintRun {
    id: String,
    timestamp: String,
    repository: String,
    directory: String,
}

#[derive(Deserialize)]
struct WholeRun {
    rule_set: RuleSet,
}

#[derive(Deserialize)]
struct RuleSet {
    rules: Vec<Rule>,
}

#[derive(Deserialize)]
struct Rule {
    id: String,
    name: String,
    description: String,
    digest: String,
    source: Value,
}

impl Rule {
    /// The rule as a test names it.
    fn named(&self) -> Value {
        json!({"id": self.id, "name": self.name, "source": self.source, "url": null})
    }
}

/// The output of `program` with `args`.
fn output(program: &Path, args: &[&str]) -> Outcome<Vec<u8>> {
    let out = Command::new(program).args(args).output()?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        return Err(format!("{} {args:?}: {said}", program.display()).into());
    }
    Ok(out.stdout)
}

/// Which history to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Suites of many repositories, about twenty cases a run, over this many lint runs.
    ManySuites {
        lint_runs: usize,
    },
    OneSuite(OneSuite),
}

/// One repository's suite, run often: once whole, else a few of its cases, the first of
/// them always.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OneSuite {
    suite_runs: usize,
    cases: usize,
    case_runs: usize,
}

impl OneSuite {
    /// `None` where no such history is: each suite run but the whole one has at least the
    /// first case, and none has a case twice.
    pub fn new(suite_runs: usize, cases: usize, case_runs: usize) -> Option<OneSuite> {
        let least = cases.checked_add(suite_runs.checked_sub(1)?)?;
        let most = cases.checked_mul(suite_runs)?;
        let possible = cases > 0 && (least..=most).contains(&case_runs);
        possible.then_some(OneSuite {
            suite_runs,
            cases,
            case_runs,
        })
    }
}

impl Shape {
    /// The lint runs behind it, one for each case run.
    pub fn lint_runs(self) -> usize {
        match self {
            Shape::ManySuites { lint_runs } => lint_runs,
            Shape::OneSuite(one) => one.case_runs,
        }
    }
}

/// Write suite runs of `shape` into `directory`, a new history: the lint runs with
/// llmlint's `generator`, whose rules `llmlint` then says. Returns how many suite runs.
pub fn generate(
    directory: &Path,
    llmlint: &Path,
    generator: &Path,
    shape: Shape,
    seed: u64,
) -> Outcome<usize> {
    let lint = directory.join("lint");
    let lint = lint.to_str().ok_or("the directory is not UTF-8")?;
    std::fs::create_dir_all(lint)?;
    let limit = shape.lint_runs().to_string();
    let mut asked = vec!["generate", lint, &limit];
    if matches!(shape, Shape::OneSuite(_)) {
        asked.push("1");
    }
    output(generator, &asked)?;
    let ask = |question: &[&str]| -> Outcome<Vec<u8>> {
        let how = ["--dir", lint, "--no-discovery", "--format", "json"];
        output(llmlint, &[&["history"], question, &how].concat())
    };
    let listed = ask(&[
        "runs",
        "--sort",
        "oldest",
        "--since",
        "1970-01-01",
        "--limit",
        &limit,
    ])?;
    let listed: LintRuns = serde_json::from_slice(&listed)?;
    let mut by_repository: BTreeMap<String, Vec<LintRun>> = BTreeMap::new();
    for run in listed.rows {
        let of_one = by_repository.entry(run.repository.clone()).or_default();
        of_one.push(run);
    }

    let set = format!(
        "history.dir={}",
        directory.to_str().ok_or("the directory is not UTF-8")?
    );
    let history = History::open(&[set])?;
    let mut seeded = Seeded(seed);
    let mut suites = 0;
    let repositories = by_repository.len();
    for (at, runs) in by_repository.into_values().enumerate() {
        let whole: WholeRun = serde_json::from_slice(&ask(&["run", &runs[0].id])?)?;
        let mut left = runs.as_slice();
        for cases in suites_of(shape, at, repositories, runs.len())? {
            let ran;
            (ran, left) = left.split_at(cases.len());
            let all_rules = suites % ALL_RULES_EVERY == 0;
            let rules = &whole.rule_set.rules;
            let made = suite(suites, ran, &cases, rules, all_rules, &mut seeded)?;
            history.record(&made.0, &made.1, &made.2)?;
            suites += 1;
        }
    }
    Ok(suites)
}

/// The numbers of the cases each suite run of the repository `at` ran, as many in all
/// as the repository has lint `runs`.
fn suites_of(
    shape: Shape,
    at: usize,
    repositories: usize,
    runs: usize,
) -> Outcome<Vec<Vec<usize>>> {
    match shape {
        Shape::ManySuites { lint_runs } => {
            let count = (lint_runs / RUNS_PER_SUITE).max(repositories);
            // The suite runs left over go to the first repositories, one each.
            let own = count / repositories + usize::from(at < count % repositories);
            let cases = |n: usize| (n + 1) * runs / own - n * runs / own;
            Ok((0..own).map(|n| (0..cases(n)).collect()).collect())
        }
        Shape::OneSuite(OneSuite {
            suite_runs, cases, ..
        }) => {
            let short = suite_runs - 1;
            let rest = runs.checked_sub(cases + short);
            let rest = rest.ok_or("too few case runs for that many suite runs")?;
            let mut next = 0;
            let mut other = || {
                next = next % (cases - 1) + 1;
                next
            };
            let few = (0..short).map(|n| {
                let own = (n + 1) * rest / short - n * rest / short;
                [0].into_iter().chain((0..own).map(|_| other())).collect()
            });
            Ok(std::iter::once((0..cases).collect()).chain(few).collect())
        }
    }
}

/// Suite run `serial` of the cases numbered `ran`, each by one of `runs`.
fn suite(
    serial: usize,
    runs: &[LintRun],
    ran: &[usize],
    rules: &[Rule],
    all_rules: bool,
    seeded: &mut Seeded,
) -> Outcome<(TestSuite, Vec<RuleEvaluation>, Vec<Wording>)> {
    let first = &runs[0];
    let id = format!(
        "{}-{serial:08x}-{:024x}",
        first.timestamp.replace(['-', ':'], ""),
        serial
    );
    let (mut cases, mut evaluations) = (Vec::new(), Vec::new());
    for (n, run) in ran.iter().copied().zip(runs) {
        let name = format!("case {n} of {}", first.repository);
        // A case is one commit, however often it runs.
        let commit = format!("{:040x}", 0x1000 + n);
        let mut expectations = Vec::new();
        let mut passed = true;
        let judged = if all_rules { rules.len() } else { EXPECTED };
        for (at, rule) in rules.iter().cycle().skip(n).take(judged).enumerate() {
            let fails = seeded.below(10) == 0;
            let outcome = if fails { "fail" } else { "pass" };
            let rationale = format!("Made-up reason {}.", seeded.below(1_000_000));
            let violations = match fails {
                true => json!([{"file": "src/lib.rs", "line": 1 + seeded.below(400),
                                "end_line": null, "message": "A made-up violation."}]),
                false => json!([]),
            };
            if at < EXPECTED {
                passed &= !fails;
                expectations.push(json!({
                    "rule": rule.named(), "kind": "result", "expected": "pass",
                    "met": !fails, "actual": outcome, "rationale": rationale,
                    "violations": violations, "reason": null, "cited": [],
                }));
            }
            evaluations.push(json!({
                "rule": rule.named(), "suite": id, "case": name,
                "timestamp": first.timestamp, "repository": first.repository,
                "commit": commit, "url": null, "files": ["src/lib.rs"], "outcome": outcome,
                "rationale": rationale, "violations": violations,
                "definition_digest": rule.digest,
            }));
        }
        cases.push(json!({
            "name": name, "subject": format!("Made-up change {n}"), "commit": commit,
            "base": null, "pull_request": null, "url": null,
            "status": if passed { "passed" } else { "failed" }, "reason": null,
            "passed": passed, "seconds": 1.5, "lint_run": run.id,
            "conversations": [{"index": 0, "rules": [], "state": "recorded"}],
            "expectations": expectations,
        }));
    }
    let passed = cases.iter().filter(|case| case["passed"] == true).count();
    let suite = json!({
        "schema_version": 1, "id": id, "started": first.timestamp,
        "finished": first.timestamp, "repository": first.repository,
        "directory": first.directory, "tool_version": llmlint_test::VERSION,
        "llmlint_version": null, "harness_labels": {}, "case_count": cases.len(),
        "passed_count": passed, "discovered_by": "local", "cases": cases,
    });
    let wordings: Vec<Value> = rules
        .iter()
        .map(|rule| {
            json!({"rule": rule.named(), "digest": rule.digest, "description": rule.description})
        })
        .collect();
    Ok((
        serde_json::from_value(suite)?,
        serde_json::from_value(json!(evaluations))?,
        serde_json::from_value(json!(wordings))?,
    ))
}
