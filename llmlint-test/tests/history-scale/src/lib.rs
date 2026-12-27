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

/// Write suite runs over `runs` lint runs into `directory`, a new history: the lint
/// runs with llmlint's `generator`, whose rules `llmlint` then says. Returns how many
/// suite runs.
pub fn generate(
    directory: &Path,
    llmlint: &Path,
    generator: &Path,
    runs: usize,
    seed: u64,
) -> Outcome<usize> {
    let lint = directory.join("lint");
    let lint = lint.to_str().ok_or("the directory is not UTF-8")?;
    std::fs::create_dir_all(lint)?;
    output(generator, &["generate", lint, &runs.to_string()])?;
    let ask = |question: &[&str]| -> Outcome<Vec<u8>> {
        let how = ["--dir", lint, "--no-discovery", "--format", "json"];
        output(llmlint, &[&["history"], question, &how].concat())
    };
    let limit = runs.to_string();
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
    let count = (runs / RUNS_PER_SUITE).max(by_repository.len());
    let repositories = by_repository.len();
    for (at, runs) in by_repository.into_values().enumerate() {
        let whole: WholeRun = serde_json::from_slice(&ask(&["run", &runs[0].id])?)?;
        // The suite runs left over go to the first repositories, one each.
        let own = count / repositories + usize::from(at < count % repositories);
        let own = own.min(runs.len());
        for n in 0..own {
            let ran = &runs[n * runs.len() / own..(n + 1) * runs.len() / own];
            let all_rules = suites % ALL_RULES_EVERY == 0;
            let made = suite(suites, ran, &whole.rule_set.rules, all_rules, &mut seeded)?;
            history.record(&made.0, &made.1, &made.2)?;
            suites += 1;
        }
    }
    Ok(suites)
}

/// Suite run `serial`, one case for each of `runs`.
fn suite(
    serial: usize,
    runs: &[LintRun],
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
    for (n, run) in runs.iter().enumerate() {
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
