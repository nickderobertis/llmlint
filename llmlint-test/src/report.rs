//! What `check` and `run` report: one entry per case, its status, warnings,
//! notices, placements, expectations and per-phase seconds. JSON
//! (`--format json`, the SDK's value) and human text render the same report.

use schemars::JsonSchema;
use serde::Serialize;

use crate::place::{Note, Placement};
use crate::validate::Refusal;

/// The command a report is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Validation and preparation, no model turn.
    Check,
    /// Everything, llmlint and the judge included.
    Run,
}

/// A case's outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// `check`: validated and prepared.
    Ready,
    /// `run`: every expectation met.
    Passed,
    /// `run`: an expectation not met.
    Failed,
    /// Refused before any model turn (see `refusal`).
    Refused,
    /// Something failed for this case alone (see `error`).
    Errored,
}

/// A warning, and whether a case or the settings acknowledge it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Warning {
    /// The key `acknowledge` accepts.
    pub key: String,
    /// What happened.
    pub message: String,
    /// Accepted by `acknowledge`: reported, never failing.
    pub acknowledged: bool,
}

/// Whether an expectation held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// It held.
    Met,
    /// It did not.
    Unmet,
    /// Not decided (`check`, or the case stopped first).
    Unchecked,
}

/// One expectation's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct ExpectationReport {
    /// The rule.
    pub rule: String,
    /// What was expected (`result: fail`, `relevant: true`, `rationale: ...`).
    pub expected: String,
    /// Whether it held.
    pub outcome: Outcome,
    /// What llmlint said about the rule (its outcome).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    /// Why it did not hold, or the judge's reason for a rationale expectation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Seconds each phase of a case took. A phase that did not run is 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, JsonSchema)]
pub struct Timings {
    /// Step 1: validating the commit and its base.
    pub validate: f64,
    /// Opening the snapshot at the base.
    pub open: f64,
    /// Following moves from HEAD back to the commit.
    pub follow: f64,
    /// Removing historical carried kinds and placing today's files.
    pub place: f64,
    /// Recording that and applying the commit's change.
    pub apply: f64,
    /// `llmlint lint`.
    pub lint: f64,
    /// The rationale judge.
    pub judge: f64,
    /// Closing the snapshot.
    pub close: f64,
    /// The whole case.
    pub total: f64,
}

/// One case's report.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct CaseReport {
    /// The case's name.
    pub name: String,
    /// The case file, relative to the working directory when inside it.
    pub file: String,
    /// The registered commit.
    pub commit: String,
    /// Its outcome.
    pub status: Status,
    /// Why it was refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal: Option<Refusal>,
    /// What failed for this case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Warnings, acknowledged or not.
    pub warnings: Vec<Warning>,
    /// Notices, which never fail anything.
    pub notices: Vec<Note>,
    /// Where each carried file was placed.
    pub placements: Vec<Placement>,
    /// Every expectation, in the case's order.
    pub expectations: Vec<ExpectationReport>,
    /// Per-phase seconds.
    pub timings: Timings,
    /// Commits walked following moves.
    pub commits_walked: usize,
    /// Carried files placed.
    pub files_placed: usize,
}

impl CaseReport {
    /// Unacknowledged warnings.
    pub fn open_warnings(&self) -> usize {
        self.warnings.iter().filter(|w| !w.acknowledged).count()
    }
}

/// Counts across the suite.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Summary {
    /// Cases ready (`check`).
    pub ready: usize,
    /// Cases passed (`run`).
    pub passed: usize,
    /// Cases failed.
    pub failed: usize,
    /// Cases refused.
    pub refused: usize,
    /// Cases errored.
    pub errored: usize,
    /// Unacknowledged warnings.
    pub warnings: usize,
    /// Acknowledged warnings.
    pub acknowledged: usize,
}

/// A `check` or `run` report.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(title = "llmlint-test report")]
pub struct SuiteReport {
    /// The command.
    pub mode: Mode,
    /// What `llmlint --version` printed.
    pub llmlint: String,
    /// Whether the command succeeds: no case failed, refused or errored, and
    /// no unacknowledged warning under `--deny-warnings`.
    pub ok: bool,
    /// Counts.
    pub summary: Summary,
    /// Every selected case, in suite order.
    pub cases: Vec<CaseReport>,
    /// Seconds before any case: settings, cases, llmlint's resolution, what
    /// today's configs carry, and reading the history the cases follow moves
    /// through.
    pub setup_seconds: f64,
    /// Seconds for the whole command.
    pub seconds: f64,
}

impl SuiteReport {
    /// Assemble the report, deciding `ok`.
    pub fn new(
        mode: Mode,
        llmlint: String,
        cases: Vec<CaseReport>,
        deny_warnings: bool,
        setup_seconds: f64,
        seconds: f64,
    ) -> Self {
        let mut summary = Summary::default();
        for case in &cases {
            match case.status {
                Status::Ready => summary.ready += 1,
                Status::Passed => summary.passed += 1,
                Status::Failed => summary.failed += 1,
                Status::Refused => summary.refused += 1,
                Status::Errored => summary.errored += 1,
            }
            summary.warnings += case.open_warnings();
            summary.acknowledged += case.warnings.len() - case.open_warnings();
        }
        let ok = summary.failed + summary.refused + summary.errored == 0
            && !(deny_warnings && summary.warnings > 0);
        SuiteReport {
            mode,
            llmlint,
            ok,
            summary,
            cases,
            setup_seconds,
            seconds,
        }
    }

    /// The exit code: 0 when `ok`, else 1.
    pub fn exit_code(&self) -> u8 {
        u8::from(!self.ok)
    }

    /// The report as text for a terminal.
    pub fn to_human(&self) -> String {
        let mut out = String::new();
        for case in &self.cases {
            let status = match case.status {
                Status::Ready => "ready",
                Status::Passed => "PASS",
                Status::Failed => "FAIL",
                Status::Refused => "REFUSED",
                Status::Errored => "ERROR",
            };
            out.push_str(&format!(
                "{status} {} ({:.2}s)\n",
                case.name, case.timings.total
            ));
            if let Some(refusal) = &case.refusal {
                out.push_str(&format!(
                    "  refused [{}]: {}\n",
                    refusal.kind, refusal.message
                ));
            }
            if let Some(error) = &case.error {
                out.push_str(&format!("  error: {error}\n"));
            }
            for expectation in &case.expectations {
                let mark = match expectation.outcome {
                    Outcome::Met => "ok",
                    Outcome::Unmet => "FAILED",
                    Outcome::Unchecked => continue,
                };
                out.push_str(&format!(
                    "  {mark} {}: {}",
                    expectation.rule, expectation.expected
                ));
                if let Some(actual) = &expectation.actual {
                    out.push_str(&format!(" (llmlint: {actual})"));
                }
                out.push('\n');
                if let Some(reason) = &expectation.reason {
                    out.push_str(&format!("      {reason}\n"));
                }
            }
            for warning in &case.warnings {
                let label = if warning.acknowledged {
                    "acknowledged"
                } else {
                    "warning"
                };
                out.push_str(&format!(
                    "  {label} [{}]: {}\n",
                    warning.key, warning.message
                ));
            }
            for notice in &case.notices {
                out.push_str(&format!("  notice [{}]: {}\n", notice.key, notice.message));
            }
        }
        let s = &self.summary;
        let counts = match self.mode {
            Mode::Check => format!("{} ready", s.ready),
            Mode::Run => format!("{} passed, {} failed", s.passed, s.failed),
        };
        out.push_str(&format!(
            "{} case(s): {counts}, {} refused, {} errored; {} warning(s), {} acknowledged \
             ({:.2}s)\n",
            self.cases.len(),
            s.refused,
            s.errored,
            s.warnings,
            s.acknowledged,
            self.seconds
        ));
        out
    }
}
