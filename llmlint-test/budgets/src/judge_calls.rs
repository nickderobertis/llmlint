//! `judge-calls <telemetry>`: report to onebudgetspec the most judge calls
//! llmlint-test made for any one case of the workload `llmlint-test-e2e:test`
//! recorded, with each kind of case's calls and the characters each sent.
//!
//! Telemetry that is not the whole workload is no measurement, so it is refused
//! with what is wrong and how to record it again.

use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

use llmlint_test::names::CaseName;
use serde::Deserialize;
use serde_json::json;

/// Each kind of case the workload holds, `CASES_OF_EACH` of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Verdict,
    Rationales,
    Places,
    PlacesAndRationales,
}

impl Kind {
    const ALL: [Kind; 4] = [
        Kind::Verdict,
        Kind::Rationales,
        Kind::Places,
        Kind::PlacesAndRationales,
    ];

    fn words(self) -> &'static str {
        match self {
            Kind::Verdict => "a verdict alone",
            Kind::Rationales => "rationales",
            Kind::Places => "places",
            Kind::PlacesAndRationales => "places and rationales",
        }
    }
}

const CASES_OF_EACH: usize = 3;

/// What the journey records.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Telemetry {
    schema_version: u64,
    cases: Vec<Case>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    case: CaseName,
    kind: Kind,
    /// The characters each judge call sent.
    calls: Vec<u64>,
}

fn read(path: &str) -> Result<Vec<Case>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let telemetry: Telemetry = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if telemetry.schema_version != 1 {
        return Err(format!(
            "schema_version is {}; only 1 is read",
            telemetry.schema_version
        ));
    }
    let mut seen = BTreeSet::new();
    if let Some(twice) = telemetry.cases.iter().find(|c| !seen.insert(&c.case)) {
        return Err(format!("it holds case {:?} twice", twice.case));
    }
    for kind in Kind::ALL {
        let held = telemetry.cases.iter().filter(|c| c.kind == kind).count();
        if held != CASES_OF_EACH {
            return Err(format!(
                "it holds {held} case(s) with {}, not {CASES_OF_EACH}",
                kind.words()
            ));
        }
    }
    // Only a verdict alone is decided with no judge, so a call is missing.
    if let Some(case) = telemetry
        .cases
        .iter()
        .find(|case| case.kind != Kind::Verdict && case.calls.is_empty())
    {
        return Err(format!("it holds no judge call for case {:?}", case.case));
    }
    Ok(telemetry.cases)
}

fn main() -> ExitCode {
    let fail = |message: String| {
        eprintln!("judge-calls: {message}");
        ExitCode::from(2)
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path] = &args[..] else {
        return fail("usage: judge-calls <telemetry>".to_string());
    };
    let cases = match read(path) {
        Ok(cases) => cases,
        Err(why) => {
            return fail(format!(
                "{path}: {why}; record it with `bash scripts/nx run llmlint-test-e2e:test`"
            ))
        }
    };
    let most = cases.iter().map(|case| case.calls.len()).max().unwrap_or(0);
    let kinds: BTreeMap<&str, _> = Kind::ALL
        .into_iter()
        .map(|kind| {
            let of_kind: Vec<&Case> = cases.iter().filter(|case| case.kind == kind).collect();
            let detail = json!({
                "calls": of_kind.iter().map(|case| case.calls.len()).sum::<usize>(),
                "characters": of_kind
                    .iter()
                    .map(|case| (case.case.to_string(), json!(case.calls)))
                    .collect::<serde_json::Map<_, _>>(),
            });
            (kind.words(), detail)
        })
        .collect();
    let detail = json!({
        "calls": cases.iter().map(|case| case.calls.len()).sum::<usize>(),
        "cases": cases.len(),
        "kinds": kinds,
    })
    .to_string();
    match onebudgetspec_core::report(most as f64, Some(&detail)) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            println!("{most} calls\n{detail}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(format!("cannot report to onebudgetspec: {e}")),
    }
}
