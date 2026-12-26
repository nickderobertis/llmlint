//! What `judge-calls` reports of recorded judge calls, and what it refuses to
//! take for a measurement.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

const KINDS: [&str; 4] = ["verdict", "rationales", "places", "places-and-rationales"];

/// Telemetry of three cases of each kind, a case of kind `n` making `calls[n]`
/// calls of 100 characters.
fn telemetry(calls: [usize; 4]) -> Value {
    let cases: Vec<Value> = KINDS
        .iter()
        .zip(calls)
        .flat_map(|(kind, calls)| {
            (1..=3).map(move |n| {
                json!({"case": format!("{kind}-{n}"), "kind": kind, "calls": vec![100; calls]})
            })
        })
        .collect();
    json!({"schema_version": 1, "cases": cases})
}

fn report(path: &Path, result: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_judge-calls"))
        .arg(path)
        .env("ONEBUDGETSPEC_RESULT", result)
        .output()
        .unwrap()
}

#[test]
fn the_most_calls_of_any_case_are_reported_with_each_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let (path, result) = (dir.path().join("t.json"), dir.path().join("result.json"));
    for (calls, most) in [([0, 1, 1, 1], 1.0), ([0, 1, 1, 2], 2.0)] {
        std::fs::write(&path, telemetry(calls).to_string()).unwrap();
        let out = report(&path, &result);
        assert!(out.status.success(), "{out:?}");
        let written: Value =
            serde_json::from_str(&std::fs::read_to_string(&result).unwrap()).unwrap();
        assert_eq!(written["value"].as_f64(), Some(most), "{written}");
        let detail: Value = serde_json::from_str(written["detail"].as_str().unwrap()).unwrap();
        assert_eq!(detail["calls"], 3 * calls.iter().sum::<usize>());
        assert_eq!(detail["kinds"]["a verdict alone"]["calls"], 0);
        let both = &detail["kinds"]["places and rationales"];
        assert_eq!(both["calls"], 3 * calls[3]);
        assert_eq!(
            both["characters"]["places-and-rationales-1"],
            json!(vec![100; calls[3]])
        );
    }
}

#[test]
fn telemetry_that_is_not_the_whole_workload_is_no_measurement() {
    let dir = tempfile::tempdir().unwrap();
    let (path, result) = (dir.path().join("t.json"), dir.path().join("result.json"));
    let refused = |says: &str| {
        let out = report(&path, &result);
        assert_eq!(out.status.code(), Some(2), "{says}: {out:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(says), "{says}: {err}");
        assert!(err.contains("run llmlint-test-e2e:test"), "{err}");
        assert!(!result.exists(), "{says}: a figure was reported");
    };
    refused("t.json: ");
    let mut short = telemetry([0, 1, 1, 1]);
    short["cases"].as_array_mut().unwrap().pop();
    let mut twice = telemetry([0, 1, 1, 1]);
    twice["cases"][1]["case"] = twice["cases"][0]["case"].clone();
    let mut later = telemetry([0, 1, 1, 1]);
    later["schema_version"] = json!(2);
    for (written, says) in [
        (
            short,
            "it holds 2 case(s) with places and rationales, not 3",
        ),
        (twice, "it holds case \"verdict-1\" twice"),
        (later, "schema_version is 2; only 1 is read"),
        (
            telemetry([0, 1, 0, 1]),
            "it holds no judge call for case \"places-1\"",
        ),
        (json!({"cases": []}), "missing field `schema_version`"),
    ] {
        std::fs::write(&path, written.to_string()).unwrap();
        refused(says);
    }
}

#[test]
fn run_by_hand_it_prints_the_figure_and_a_failed_report_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.json");
    std::fs::write(&path, telemetry([0, 1, 1, 1]).to_string()).unwrap();
    let judge_calls = || Command::new(env!("CARGO_BIN_EXE_judge-calls"));

    let by_hand = judge_calls()
        .arg(&path)
        .env_remove("ONEBUDGETSPEC_RESULT")
        .output()
        .unwrap();
    assert!(by_hand.status.success(), "{by_hand:?}");
    let printed = String::from_utf8_lossy(&by_hand.stdout);
    assert!(printed.starts_with("1 calls\n{"), "{printed}");

    let unwritable = report(&path, &dir.path().join("missing/result.json"));
    assert_eq!(unwritable.status.code(), Some(2), "{unwritable:?}");
    let err = String::from_utf8_lossy(&unwritable.stderr);
    assert!(err.contains("cannot report to onebudgetspec"), "{err}");

    let bare = judge_calls().output().unwrap();
    assert_eq!(bare.status.code(), Some(2), "{bare:?}");
    let err = String::from_utf8_lossy(&bare.stderr);
    assert!(err.contains("usage: judge-calls <telemetry>"), "{err}");
}
