//! What `check` and `run` report: one entry per case, its status, warnings,
//! notices, placements, expectations and per-phase seconds. JSON
//! (`--format json`, the SDK's value) and human text render the same report.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::at::Range;
use crate::cases::Ask;
use crate::documents::{FilePath, Place, SuiteId};
use crate::llmlint::LintOutcome;
use crate::names::{CaseName, CommitId, LlmlintVersion, NoticeKey, RuleName, WarningKey};
use crate::place::{Note, Placement};
use crate::validate::Refusal;

/// The command a report is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Validation and preparation, no model turn.
    Check,
    /// Everything, llmlint and the judge included.
    Run,
}

/// How a case ended, with what explains it: a refused case carries its
/// refusal and an errored one its error, and no other does. Written as
/// `"status"` beside the `refusal` or `error` it carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Ending {
    /// `check`: validated and prepared.
    Ready,
    /// `run`: every expectation met.
    Passed,
    /// `run`: an expectation not met.
    Failed,
    /// Refused before any model turn.
    Refused {
        /// Why.
        refusal: Refusal,
    },
    /// Something failed for this case alone.
    Errored {
        /// What.
        error: String,
    },
}

/// A warning, and whether a case or the settings acknowledge it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Warning {
    /// The key `acknowledge` accepts.
    pub key: WarningKey,
    /// What happened.
    pub message: String,
    /// Accepted by `acknowledge`: reported, never failing.
    pub acknowledged: bool,
}

/// Whether an expectation held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ExpectationReport {
    /// The rule.
    pub rule: RuleName,
    /// What was expected, as the case file writes it (`{"result": "fail"}`).
    pub expected: Ask,
    /// Whether it held.
    pub outcome: Outcome,
    /// What llmlint said about the rule (its outcome).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<LintOutcome>,
    /// Why it did not hold, or the reason of the judge that decided it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The place an `at` names, with the text that stands there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// Every place llmlint named for the rule, for `at` alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cited: Vec<Cited>,
}

/// A place llmlint named, as it named it: it may be in no file of the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Cited {
    /// The file.
    pub file: FilePath,
    /// The lines.
    pub range: Range,
}

impl std::fmt::Display for Cited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file.as_str(), self.range)
    }
}

/// Seconds each phase of a case took. A phase that did not run is 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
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

/// A file as a report shows it: relative to the working directory, with `/`
/// separators, when inside it, else as the system displays it. For a person
/// to read, never parsed back as a path; made by [`ShownPath::of`] alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct ShownPath(String);

impl ShownPath {
    /// `path` as shown from `base`.
    pub fn of(base: &std::path::Path, path: &std::path::Path) -> Self {
        ShownPath(path.strip_prefix(base).map_or_else(
            |_| path.display().to_string(),
            |relative| {
                let shown = relative.display().to_string();
                // Only Windows separates with `\`; elsewhere it is part of a name.
                if cfg!(windows) {
                    shown.replace('\\', "/")
                } else {
                    shown
                }
            },
        ))
    }
}

impl std::fmt::Display for ShownPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// One case's report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaseReport {
    /// The case's name.
    pub name: CaseName,
    /// The case file, relative to the working directory when inside it.
    pub file: ShownPath,
    /// The registered commit.
    pub commit: CommitId,
    /// How it ended.
    #[serde(flatten)]
    pub ending: Ending,
    /// Warnings, acknowledged or not.
    pub warnings: Vec<Warning>,
    /// Notices, which never fail anything.
    pub notices: Vec<Note<NoticeKey>>,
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(title = "llmlint-test report")]
pub struct SuiteReport {
    /// The command.
    pub mode: Mode,
    /// What `llmlint --version` printed.
    pub llmlint: LlmlintVersion,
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
    /// The id of the suite run `llmlint-test history` keeps; absent when it is not
    /// kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_id: Option<SuiteId>,
    /// What went wrong keeping it. It changes no result.
    #[serde(skip)]
    pub history_warnings: Vec<String>,
}

impl SuiteReport {
    /// Assemble the report, deciding `ok`.
    pub fn new(
        mode: Mode,
        llmlint: LlmlintVersion,
        cases: Vec<CaseReport>,
        deny_warnings: bool,
        setup_seconds: f64,
        seconds: f64,
    ) -> Self {
        let mut summary = Summary::default();
        for case in &cases {
            match case.ending {
                Ending::Ready => summary.ready += 1,
                Ending::Passed => summary.passed += 1,
                Ending::Failed => summary.failed += 1,
                Ending::Refused { .. } => summary.refused += 1,
                Ending::Errored { .. } => summary.errored += 1,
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
            history_id: None,
            history_warnings: Vec::new(),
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
            let status = match case.ending {
                Ending::Ready => "ready",
                Ending::Passed => "PASS",
                Ending::Failed => "FAIL",
                Ending::Refused { .. } => "REFUSED",
                Ending::Errored { .. } => "ERROR",
            };
            out.push_str(&format!(
                "{status} {} ({:.2}s)\n",
                case.name, case.timings.total
            ));
            match &case.ending {
                Ending::Refused { refusal } => out.push_str(&format!(
                    "  refused [{}]: {}\n",
                    refusal.kind, refusal.message
                )),
                Ending::Errored { error } => out.push_str(&format!("  error: {error}\n")),
                _ => {}
            }
            for expectation in &case.expectations {
                let mark = match expectation.outcome {
                    Outcome::Met => "ok",
                    Outcome::Unmet => "FAILED",
                    // `check` decides nothing, and shows what a range covers.
                    Outcome::Unchecked if expectation.place.is_some() => "expects",
                    Outcome::Unchecked => continue,
                };
                out.push_str(&format!(
                    "  {mark} {}: {}",
                    expectation.rule, expectation.expected
                ));
                if let Some(actual) = &expectation.actual {
                    out.push_str(&format!(" (llmlint: {})", actual.as_str()));
                }
                out.push('\n');
                if let Some(place) = &expectation.place {
                    out.push_str(&quoted(&place.text));
                }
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
        if let Some(id) = &self.history_id {
            out.push_str(&format!(
                "history_id {0}: see it with `llmlint-test history suite {0}`\n",
                id.as_str()
            ));
        }
        out
    }
}

/// The text at a place, a line of it on each line, under what it belongs to.
pub(crate) fn quoted(text: &str) -> String {
    text.split('\n')
        .map(|line| format!("      | {line}\n"))
        .collect()
}
