//! `measure-check <llmlint-test> <args>...`: run `llmlint-test check` (the
//! command and arguments given, which must ask for `--format json`), time it
//! wall-clock, and report the seconds to onebudgetspec with what it read: each
//! case's per-phase seconds, the commits it walked and the files it placed.
//!
//! A check that does not prepare every case is no measurement: a refused or
//! errored case (history missing in a shallow clone, most likely) fails this
//! loudly, naming each, rather than reporting the time a shorter run took.

use std::process::{Command, ExitCode};
use std::time::Instant;

use serde_json::{json, Value};

fn fail(message: &str) -> ExitCode {
    eprintln!("measure-check: {message}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((program, rest)) = args.split_first() else {
        return fail("usage: measure-check <llmlint-test> check --format json [args]...");
    };
    let started = Instant::now();
    let out = match Command::new(program).args(rest).output() {
        Ok(out) => out,
        Err(e) => return fail(&format!("cannot run {program}: {e}")),
    };
    let seconds = started.elapsed().as_secs_f64();
    let stderr = String::from_utf8_lossy(&out.stderr);
    let report: Value = match serde_json::from_slice(&out.stdout) {
        Ok(report) => report,
        Err(e) => {
            return fail(&format!(
                "llmlint-test check printed no JSON report ({e}; exit {:?}): {}",
                out.status.code(),
                stderr.trim()
            ))
        }
    };
    let cases = report["cases"].as_array().cloned().unwrap_or_default();
    let unprepared: Vec<String> = cases
        .iter()
        .filter(|case| case["status"] != "ready")
        .map(|case| {
            format!(
                "{} ({}): {}",
                case["name"].as_str().unwrap_or("?"),
                case["status"].as_str().unwrap_or("?"),
                case["refusal"]["message"]
                    .as_str()
                    .or_else(|| case["error"].as_str())
                    .unwrap_or("")
            )
        })
        .collect();
    if cases.is_empty() || !unprepared.is_empty() {
        return fail(&format!(
            "the check suite did not prepare every case, so its time measures nothing; \
             {}. A shallow clone lacks the history the cases need: fetch it \
             (`git fetch --unshallow`) and measure again",
            if cases.is_empty() {
                "it selected no case".to_string()
            } else {
                unprepared.join("; ")
            }
        ));
    }
    let total = |key: &str| -> u64 { cases.iter().filter_map(|c| c[key].as_u64()).sum() };
    let detail = json!({
        "cases": cases.len(),
        "commits_walked": total("commits_walked"),
        "files_placed": total("files_placed"),
        "reported_seconds": report["seconds"],
        "setup_seconds": report["setup_seconds"],
        "per_case": cases
            .iter()
            .map(|c| json!({
                "name": c["name"],
                "commits_walked": c["commits_walked"],
                "files_placed": c["files_placed"],
                "seconds": c["timings"],
            }))
            .collect::<Vec<_>>(),
    });
    let detail = serde_json::to_string_pretty(&detail).expect("detail is JSON");
    match onebudgetspec_core::report(seconds, Some(&detail)) {
        Ok(true) => {}
        Ok(false) => println!("{seconds:.2} seconds\n{detail}"),
        Err(e) => return fail(&format!("cannot report to onebudgetspec: {e}")),
    }
    ExitCode::SUCCESS
}
