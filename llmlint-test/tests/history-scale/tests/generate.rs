//! The generator's history is one the built llmlint-test answers over, whole.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// A binary in the target directory this test was built into.
fn built(name: &str) -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let directory = exe.parent().and_then(Path::parent).unwrap();
    let bin = directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(bin.is_file(), "{} is not built", bin.display());
    bin
}

fn ask(directory: &Path, args: &[&str]) -> Value {
    let out = Command::new(built("llmlint-test"))
        .arg("history")
        .args(args)
        .args(["--format", "json", "--set"])
        .arg(format!("history.dir={}", directory.display()))
        .env("LLMLINT_TEST_LLMLINT__BIN", built("llmlint"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn every_suite_run_and_the_lint_runs_behind_it_are_there_to_ask_for() {
    let root = tempfile::tempdir().unwrap();
    let make = |name: &str| {
        let directory = root.path().join(name);
        let out = Command::new(built("llmlint-test-history-scale"))
            .arg("generate")
            .arg(&directory)
            .arg(built("llmlint"))
            .arg(built("llmlint-history-scale"))
            .arg("1000")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let said = String::from_utf8(out.stdout).unwrap();
        assert_eq!(said, "50 suite runs over 1000 lint runs\n");
        directory
    };
    let (one, other) = std::thread::scope(|scope| {
        let other = scope.spawn(|| make("other"));
        (make("one"), other.join().unwrap())
    });
    let suites = ask(&one, &["suites", "--limit", "200"]);
    assert_eq!(suites["total"], 50, "all within the days a list covers");
    let cases: u64 = suites["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["case_count"].as_u64().unwrap())
        .sum();
    assert_eq!(cases, 1000, "one case for each lint run");
    let usage = ask(&one, &["usage"]);
    let shares = usage["repositories"].as_array().unwrap();
    let mut of_each: Vec<u64> = shares
        .iter()
        .map(|share| share["suites"].as_u64().unwrap())
        .collect();
    of_each.sort_unstable();
    let spread = [vec![1; 30], vec![2; 10]].concat();
    assert_eq!(of_each, spread, "several of one repository's among them");

    let listed = ask(&one, &["cases", "--limit", "1"]);
    let case = &listed["rows"][0];
    let suite = case["recent"][0]["suite"].as_str().unwrap();
    let run = ask(&one, &["run", suite, case["name"].as_str().unwrap()]);
    assert_eq!(run["unavailable"], Value::Null, "{run:#}");
    let rule = case["rules"][0]["id"].as_str().unwrap();
    let judged = ask(&one, &["evaluations", "--rule", rule]);
    assert!(judged["total"].as_u64().unwrap() > 0);
    assert!(!judged["versions"][0]["description"]
        .as_str()
        .unwrap()
        .is_empty());

    // The first suite run judged every rule, and the second only what it expects.
    let rows = suites["rows"].as_array().unwrap();
    let serial = |n: usize| {
        let of = |row: &&Value| row["id"].as_str().unwrap().ends_with(&format!("{n:024x}"));
        rows.iter().find(of).unwrap()["id"].as_str().unwrap()
    };
    let judged = |suite: &str| -> bool {
        let whole = ask(&one, &["suite", suite]);
        let case = whole["cases"][0]["name"].as_str().unwrap();
        let run = ask(&one, &["run", suite, case]);
        // Past the few rules any of its cases expects something of.
        let rule = run["run"]["rule_set"]["rules"][30]["id"].as_str().unwrap();
        let args = ["evaluations", "--rule", rule, "--limit", "1000"];
        let all = ask(&one, &args)["evaluations"].as_array().unwrap().clone();
        all.iter().any(|evaluation| evaluation["suite"] == suite)
    };
    assert_eq!([serial(0), serial(1)].map(judged), [true, false]);

    // The same for one seed: how each case came out, in every suite run.
    let results = |directory: &Path| -> Vec<Value> {
        let suites = ask(directory, &["suites", "--limit", "200"]);
        let rows = suites["rows"].as_array().unwrap();
        rows.iter().map(|row| row["passed_count"].clone()).collect()
    };
    assert_eq!(results(&one), results(&other));
}

#[test]
fn one_suite_is_run_whole_once_and_one_of_its_cases_every_time() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("one-suite");
    let one = llmlint_test_history_scale::OneSuite::new(20, 30, 150).unwrap();
    let shape = llmlint_test_history_scale::Shape::OneSuite(one);
    let [llmlint, generator] = ["llmlint", "llmlint-history-scale"].map(built);
    let made =
        llmlint_test_history_scale::generate(&directory, &llmlint, &generator, shape, 1).unwrap();
    assert_eq!(made, 20);
    let suites = ask(&directory, &["suites"]);
    let sizes = suites["rows"].as_array().unwrap().iter();
    let mut sizes: Vec<u64> = sizes.map(|r| r["case_count"].as_u64().unwrap()).collect();
    sizes.sort_unstable();
    assert_eq!(sizes.iter().sum::<u64>(), 150);
    assert_eq!(sizes[18..], [7, 30], "one run holds every case");
    let cases = ask(&directory, &["cases", "--sort", "name"]);
    assert_eq!(cases["total"], 30, "all of one repository");
    let first = cases["rows"][0]["name"].as_str().unwrap();
    assert_eq!(ask(&directory, &["case", first])["total"], 20);
}

#[test]
fn numbers_no_suite_could_have_are_refused_before_anything_is_written() {
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("refused");
    let [llmlint, generator] = ["llmlint", "llmlint-history-scale"].map(built);
    // Too few to run each case once and one every time, a case more than once in a run,
    // and no case at all.
    for numbers in [["20", "30", "48"], ["1", "2", "3"], ["2", "0", "2"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_llmlint-test-history-scale"))
            .arg("generate")
            .args([&directory, &llmlint, &generator])
            .arg("one-suite")
            .args(numbers)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{numbers:?}: {out:?}");
        let said = String::from_utf8(out.stderr).unwrap();
        assert!(said.contains("SUITE_RUNS CASES CASE_RUNS"), "{said}");
        assert!(!directory.exists(), "{numbers:?}");
    }
}
