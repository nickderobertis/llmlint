//! The llmlint under test, driven as a user drives it: its `--version`, its
//! `config --sources` and `fingerprint --format json` in the user's checkout
//! (what today's resolution reads), and `lint --diff` in each snapshot.
//!
//! What this reads is detected by what the binary supports, never by its
//! version number, so a workspace-built llmlint passes before its release.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::process;

/// The llmlint the settings name, probed for what llmlint-test reads.
#[derive(Debug, Clone)]
pub struct Llmlint {
    /// The binary as configured.
    pub bin: String,
    /// What `llmlint --version` printed.
    pub version: String,
}

/// One entry of `llmlint config --sources`'s `local_files`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LocalFile {
    /// An llmlint config file.
    Config {
        /// Absolute path.
        path: String,
        /// Found by its directory, rather than named by `--config`.
        discovered: bool,
    },
    /// A local file a config's `plugins:` entry loads.
    Plugin {
        /// Absolute path.
        path: String,
        /// The config whose `plugins:` entry names it, absolute.
        referenced_by: String,
        /// The `plugins:` entry as written.
        reference: String,
    },
}

/// What today's llmlint resolution reads, from the user's checkout.
#[derive(Debug, Clone, Default)]
pub struct Today {
    /// Every rule today's configs declare, with its own `rationale` setting.
    pub rules: BTreeMap<String, Option<bool>>,
    /// The run's `rationales` setting after the config and environment layers.
    pub rationales: Option<bool>,
    /// Every local file the config load read.
    pub local_files: Vec<LocalFile>,
    /// The file names llmlint's nested discovery looks for.
    pub config_names: Vec<String>,
    /// The merged `oneharness.config` entries, as written.
    pub oneharness_config: Vec<String>,
    /// Every oneharness config file the judge run would read, absolute.
    pub oneharness_files: Vec<PathBuf>,
}

/// A rule's outcome in llmlint's JSON report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LintOutcome {
    /// Judged, and it held.
    Pass,
    /// Judged, and it was violated.
    Fail,
    /// No file it covers changed.
    Skipped,
    /// Every file it covers is ignored by an `ignore-file` directive.
    Ignored,
    /// Its judges ruled it not relevant to the change.
    NotRelevant,
}

impl LintOutcome {
    /// The word llmlint's report uses.
    pub fn as_str(self) -> &'static str {
        match self {
            LintOutcome::Pass => "pass",
            LintOutcome::Fail => "fail",
            LintOutcome::Skipped => "skipped",
            LintOutcome::Ignored => "ignored",
            LintOutcome::NotRelevant => "not_relevant",
        }
    }
}

/// One rule's result in llmlint's JSON report.
#[derive(Debug, Clone, Deserialize)]
pub struct RuleResult {
    /// The rule.
    pub name: String,
    /// What llmlint decided.
    pub outcome: LintOutcome,
    /// The representative rationale: for a multi-judge rule, llmlint's vote
    /// takes one from a judge that gave one.
    #[serde(default)]
    pub rationale: Option<String>,
}

/// One entry of the report's `warnings` array.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind")]
pub enum ReportWarning {
    /// An inline ignore directive naming a rule no loaded config declares.
    #[serde(rename = "unknown-rule-ignore")]
    UnknownRuleIgnore {
        /// The file, relative to the snapshot.
        path: String,
        /// The directive's line.
        line: u64,
        /// The undeclared rule.
        rule: String,
    },
}

/// llmlint's JSON report, as far as llmlint-test reads it.
#[derive(Debug, Clone, Deserialize)]
pub struct LintReport {
    /// Every rule's result.
    pub rules: Vec<RuleResult>,
    /// Judge runs that failed.
    pub errors: Vec<String>,
    /// What the run noticed without failing.
    pub warnings: Vec<ReportWarning>,
}

impl LintReport {
    /// The exit code llmlint gives this report: 2 when a judge run failed,
    /// else 1 when a rule failed, else 0.
    fn exit_code(&self) -> i32 {
        if !self.errors.is_empty() {
            2
        } else if self.rules.iter().any(|r| r.outcome == LintOutcome::Fail) {
            1
        } else {
            0
        }
    }
}

/// The parts of `config --sources` llmlint-test reads. Both lists are
/// required arrays: a missing key is an older llmlint (checked before this is
/// read), and a `null` is a malformed report, never an empty list.
#[derive(Debug, Deserialize)]
struct ConfigSources {
    local_files: Vec<LocalFile>,
    config_names: Vec<String>,
    config: MergedConfig,
}

#[derive(Debug, Deserialize)]
struct MergedConfig {
    rules: Vec<ConfigRule>,
    #[serde(default)]
    rationales: Option<bool>,
    #[serde(default)]
    oneharness: Option<OneharnessSection>,
}

#[derive(Debug, Deserialize)]
struct ConfigRule {
    name: String,
    #[serde(default)]
    rationale: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct OneharnessSection {
    #[serde(default)]
    config: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct Fingerprint {
    oneharness_config_files: Option<Vec<PathBuf>>,
}

impl RuleResult {
    /// Whether the rule was judged: it passed or failed.
    pub fn judged(&self) -> bool {
        matches!(self.outcome, LintOutcome::Pass | LintOutcome::Fail)
    }
}

fn command_line(args: &[&str]) -> String {
    args.join(" ")
}

impl Llmlint {
    /// Probe the llmlint `bin` names, from `cwd`: its version, and that `lint`
    /// has `--unknown-rule-ignores`.
    pub fn probe(bin: &str, cwd: &Path) -> Result<Llmlint> {
        let out = process::run("llmlint", bin, &["--version"], cwd, &[])?;
        if out.code != Some(0) {
            return Err(Error::Llmlint {
                command: "--version".to_string(),
                cwd: cwd.to_path_buf(),
                reason: out.stderr.trim().to_string(),
            });
        }
        let llmlint = Llmlint {
            bin: bin.to_string(),
            version: out.stdout.trim().to_string(),
        };
        let help = process::run("llmlint", bin, &["lint", "--help"], cwd, &[])?;
        if !help.stdout.contains("--unknown-rule-ignores") {
            return Err(llmlint.too_old(
                "`lint --unknown-rule-ignores` and the JSON report's `warnings` array it adds",
            ));
        }
        Ok(llmlint)
    }

    fn too_old(&self, missing: &str) -> Error {
        Error::LlmlintTooOld {
            version: self.version.clone(),
            bin: self.bin.clone(),
            missing: missing.to_string(),
        }
    }

    fn json(&self, args: &[&str], cwd: &Path) -> Result<std::result::Result<Value, String>> {
        let out = process::run("llmlint", &self.bin, args, cwd, &[])?;
        if out.code != Some(0) {
            return Ok(Err(out.stderr.trim().to_string()));
        }
        Ok(serde_json::from_str(&out.stdout)
            .map_err(|e| format!("its output is not JSON ({e}): {}", out.stdout.trim())))
    }

    /// What today's resolution reads, run in the user's checkout `root`.
    pub fn today(&self, root: &Path) -> Result<Today> {
        let args = ["config", "--sources"];
        let malformed = |reason: String| Error::Llmlint {
            command: command_line(&args),
            cwd: root.to_path_buf(),
            reason,
        };
        let config = self.json(&args, root)?.map_err(malformed)?;
        if config.get("local_files").is_none() {
            return Err(self.too_old("`config --sources`'s `local_files`"));
        }
        if config.get("config_names").is_none() {
            return Err(self.too_old("`config --sources`'s `config_names`"));
        }
        let config: ConfigSources = serde_json::from_value(config)
            .map_err(|e| malformed(format!("its output is malformed: {e}")))?;
        let mut rules = BTreeMap::new();
        for rule in config.config.rules {
            if rules.insert(rule.name.clone(), rule.rationale).is_some() {
                return Err(malformed(format!("it declares rule {:?} twice", rule.name)));
            }
        }

        let args = ["fingerprint", "--format", "json"];
        let fingerprint = self.json(&args, root)?;
        let fingerprint = match fingerprint {
            Ok(value) => value,
            Err(reason) if reason.contains("--format") => {
                return Err(self.too_old("`fingerprint --format json`"))
            }
            Err(reason) => {
                return Err(Error::Llmlint {
                    command: command_line(&args),
                    cwd: root.to_path_buf(),
                    reason,
                })
            }
        };
        let fingerprint: Fingerprint =
            serde_json::from_value(fingerprint).map_err(|e| Error::Llmlint {
                command: command_line(&args),
                cwd: root.to_path_buf(),
                reason: format!("its output is malformed: {e}"),
            })?;
        let Some(files) = fingerprint.oneharness_config_files else {
            return Err(self.too_old("`fingerprint --format json`'s `oneharness_config_files`"));
        };
        if let Some(relative) = files.iter().find(|f| !f.is_absolute()) {
            return Err(Error::Llmlint {
                command: command_line(&args),
                cwd: root.to_path_buf(),
                reason: format!(
                    "it names the oneharness config file {} by a relative path; llmlint \
                     reports them absolute",
                    relative.display()
                ),
            });
        }
        Ok(Today {
            rules,
            rationales: config.config.rationales,
            local_files: config.local_files,
            config_names: config.config_names,
            oneharness_config: config
                .config
                .oneharness
                .and_then(|o| o.config)
                .unwrap_or_default(),
            oneharness_files: files,
        })
    }

    /// `llmlint lint` over the commit's change in `snapshot`: the diff against
    /// the snapshot's HEAD, named explicitly so a `diff_base` in today's configs
    /// or `LLMLINT_DIFF_BASE` cannot move it, with today's configs discovered in
    /// the tree. `Ok(Err(..))` is a failure of this one case.
    pub fn lint(
        &self,
        snapshot: &Path,
        extra: &[String],
    ) -> Result<std::result::Result<LintReport, String>> {
        let mut args: Vec<String> = [
            "lint",
            "--diff",
            "--diff-base",
            "HEAD",
            "--format",
            "json",
            "--unknown-rule-ignores",
            "warn",
            "--no-history",
            "--progress",
            "never",
            "--color",
            "never",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        args.extend(extra.iter().cloned());
        let out = process::run("llmlint", &self.bin, &args, snapshot, &[])?;
        let exited = out
            .code
            .map_or("by a signal".to_string(), |c| format!("with {c}"));
        let report: Value = match serde_json::from_str(&out.stdout) {
            Ok(report) => report,
            Err(_) => {
                return Ok(Err(format!(
                    "llmlint lint exited {exited} and printed no JSON report: {}",
                    out.stderr.trim()
                )))
            }
        };
        if report.get("warnings").is_none() {
            return Err(
                self.too_old("the `lint --format json` report's top-level `warnings` array")
            );
        }
        let report: LintReport = serde_json::from_value(report).map_err(|e| Error::Llmlint {
            command: "lint".to_string(),
            cwd: snapshot.to_path_buf(),
            reason: format!("llmlint's report is malformed: {e}"),
        })?;
        let mut seen = std::collections::BTreeSet::new();
        if let Some(twice) = report.rules.iter().find(|r| !seen.insert(r.name.as_str())) {
            return Err(Error::Llmlint {
                command: "lint".to_string(),
                cwd: snapshot.to_path_buf(),
                reason: format!(
                    "llmlint's report is malformed: it gives rule {:?} more than one result",
                    twice.name
                ),
            });
        }
        // A report counts only as the run's own result: one llmlint exits
        // with, never one a failed or killed run left half-written.
        let expected = report.exit_code();
        if out.code != Some(expected) {
            return Ok(Err(format!(
                "llmlint lint exited {exited}, but its report calls for exit {expected}, so \
                 the run did not complete: {}",
                out.stderr.trim()
            )));
        }
        Ok(Ok(report))
    }
}
