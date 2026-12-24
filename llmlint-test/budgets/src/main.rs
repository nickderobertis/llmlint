//! `measure-check <llmlint-test> <args>...`: run `llmlint-test check` (the
//! command and arguments given, which must ask for `--format json`), time it
//! wall-clock, and report the seconds to onebudgetspec with what it read: each
//! case's per-phase seconds, the commits it walked and the files it placed.
//!
//! A check that does not prepare every case is no measurement: a failed run,
//! or a refused or errored case (history missing in a shallow clone, most
//! likely), fails this loudly, naming each, rather than reporting the time a
//! shorter run took.
//!
//! The report is read through llmlint-test's own [`SuiteReport`] type, the one
//! the command serializes, so the two cannot drift apart.
//!
//! Its journeys are the budget itself: the `llmlint-test` project's `budgets`
//! target runs this through `measure-check.sh` on every change that selects
//! it, over the real check suite, so a broken happy path fails there. What an
//! unprepared suite is told in a shallow clone and in a full one is driven by
//! `tests/shallow.rs`, over a report as `check` prints it. The other refusals are
//! each a message and exit 2: no arguments, a program that cannot
//! be spawned, no JSON report, a report that is not `check`'s, a suite that
//! selected no case, a failed run or an unprepared case, a detail that cannot
//! render, and onebudgetspec refusing the report. Each arises only on a broken
//! clone, build or invocation of `measure-check.sh`; staging each for a
//! journey costs a scratch repository and a release build per run, more than
//! these branches, which only name what went wrong.

use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Instant;

use llmlint_test::report::{Ending, Mode};
use llmlint_test::SuiteReport;
use onevcs::history;
use serde_json::json;

fn fail(message: &str) -> ExitCode {
    eprintln!("measure-check: {message}");
    ExitCode::from(2)
}

/// How to bring in the history a shallow clone lacks, as a sentence to append;
/// nothing where this directory's repository is not one.
fn shallow_advice() -> String {
    match history::shallow_remedy(Path::new(".")) {
        Ok(Some(remedy)) => format!(". {remedy} Then measure again"),
        Ok(None) => String::new(),
        Err(e) => format!(" (and whether this is a shallow clone cannot be read: {e})"),
    }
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
    let report: SuiteReport = match serde_json::from_slice(&out.stdout) {
        Ok(report) => report,
        Err(e) => {
            return fail(&format!(
                "llmlint-test check printed no JSON report ({e}; exit {:?}): {}",
                out.status.code(),
                stderr.trim()
            ))
        }
    };
    if report.mode != Mode::Check {
        return fail("the command given is not `llmlint-test check`");
    }
    let unprepared: Vec<String> = report
        .cases
        .iter()
        .filter_map(|case| {
            let why = match &case.ending {
                Ending::Ready => return None,
                Ending::Refused { refusal } => refusal.message.clone(),
                Ending::Errored { error } => error.clone(),
                Ending::Passed | Ending::Failed => "not a check result".to_string(),
            };
            Some(format!("{}: {why}", case.name))
        })
        .collect();
    if report.cases.is_empty() || !unprepared.is_empty() || !out.status.success() {
        return fail(&format!(
            "the check suite did not prepare every case (exit {:?}), so its time measures \
             nothing; {}{}",
            out.status.code(),
            if report.cases.is_empty() {
                "it selected no case".to_string()
            } else if unprepared.is_empty() {
                stderr.trim().to_string()
            } else {
                unprepared.join("; ")
            },
            shallow_advice()
        ));
    }
    let detail = json!({
        "cases": report.cases.len(),
        "commits_walked": report.cases.iter().map(|c| c.commits_walked).sum::<usize>(),
        "files_placed": report.cases.iter().map(|c| c.files_placed).sum::<usize>(),
        "reported_seconds": report.seconds,
        "setup_seconds": report.setup_seconds,
        "per_case": report
            .cases
            .iter()
            .map(|c| json!({
                "name": c.name,
                "commits_walked": c.commits_walked,
                "files_placed": c.files_placed,
                "seconds": c.timings,
            }))
            .collect::<Vec<_>>(),
    });
    let detail = match serde_json::to_string_pretty(&detail) {
        Ok(detail) => detail,
        Err(e) => return fail(&format!("cannot render the detail: {e}")),
    };
    match onebudgetspec_core::report(seconds, Some(&detail)) {
        Ok(true) => {}
        Ok(false) => println!("{seconds:.2} seconds\n{detail}"),
        Err(e) => return fail(&format!("cannot report to onebudgetspec: {e}")),
    }
    ExitCode::SUCCESS
}
