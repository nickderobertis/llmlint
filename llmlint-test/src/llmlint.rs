//! The llmlint under test, driven as a user drives it: its `--version`, its
//! `config --sources` and `fingerprint --format json` in the user's checkout
//! (what today's resolution reads), and `lint --diff` in each snapshot.
//!
//! What this reads is detected by what the binary supports, never by its
//! version number, so a workspace-built llmlint passes before its release.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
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
#[derive(Debug, Clone, Deserialize)]
pub struct LocalFile {
    /// Absolute path.
    pub path: String,
    /// `config` or `plugin`.
    pub kind: String,
    /// Found by its directory.
    #[serde(default)]
    pub discovered: bool,
    /// The config naming a plugin.
    #[serde(default)]
    pub referenced_by: Option<String>,
    /// The `plugins:` entry as written.
    #[serde(default)]
    pub reference: Option<String>,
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
    /// The merged `oneharness.config` entries, as written.
    pub oneharness_config: Vec<String>,
    /// Every oneharness config file the judge run would read, absolute.
    pub oneharness_files: Vec<PathBuf>,
}

/// One rule's result in llmlint's JSON report.
#[derive(Debug, Clone, Deserialize)]
pub struct RuleResult {
    /// The rule.
    pub name: String,
    /// `pass`, `fail`, `skipped`, `ignored` or `not_relevant`.
    pub outcome: String,
    /// The representative rationale.
    #[serde(default)]
    pub rationale: Option<String>,
    /// Each judge's opinion, for a multi-judge rule.
    #[serde(default)]
    pub judges: Vec<JudgeOpinion>,
}

/// One judge's opinion of a multi-judge rule.
#[derive(Debug, Clone, Deserialize)]
pub struct JudgeOpinion {
    /// Whether it held.
    #[serde(default)]
    pub holds: bool,
    /// Its rationale.
    #[serde(default)]
    pub rationale: Option<String>,
}

/// One entry of the report's `warnings` array.
#[derive(Debug, Clone, Deserialize)]
pub struct ReportWarning {
    /// `unknown-rule-ignore`.
    pub kind: String,
    /// The file.
    #[serde(default)]
    pub path: String,
    /// The line.
    #[serde(default)]
    pub line: u64,
    /// The undeclared rule.
    #[serde(default)]
    pub rule: String,
}

/// llmlint's JSON report, as far as llmlint-test reads it.
#[derive(Debug, Clone)]
pub struct LintReport {
    /// Every rule's result.
    pub rules: Vec<RuleResult>,
    /// Judge runs that failed.
    pub errors: Vec<String>,
    /// What the run noticed without failing.
    pub warnings: Vec<ReportWarning>,
}

impl RuleResult {
    /// Whether the rule was judged: it passed or failed.
    pub fn judged(&self) -> bool {
        self.outcome == "pass" || self.outcome == "fail"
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
        let config = self.json(&args, root)?.map_err(|reason| Error::Llmlint {
            command: command_line(&args),
            cwd: root.to_path_buf(),
            reason,
        })?;
        let Some(local_files) = config.get("local_files") else {
            return Err(self.too_old("`config --sources`'s `local_files`"));
        };
        let local_files: Vec<LocalFile> =
            serde_json::from_value(local_files.clone()).map_err(|e| Error::Llmlint {
                command: command_line(&args),
                cwd: root.to_path_buf(),
                reason: format!("its `local_files` are malformed: {e}"),
            })?;
        let merged = &config["config"];
        let rules = merged["rules"]
            .as_array()
            .map(|rules| {
                rules
                    .iter()
                    .filter_map(|rule| {
                        Some((
                            rule.get("name")?.as_str()?.to_string(),
                            rule.get("rationale").and_then(Value::as_bool),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let oneharness_config = merged["oneharness"]["config"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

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
        let Some(files) = fingerprint
            .get("oneharness_config_files")
            .and_then(Value::as_array)
        else {
            return Err(self.too_old("`fingerprint --format json`'s `oneharness_config_files`"));
        };
        Ok(Today {
            rules,
            rationales: merged.get("rationales").and_then(Value::as_bool),
            local_files,
            oneharness_config,
            oneharness_files: files
                .iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect(),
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
        let report: Value = match serde_json::from_str(&out.stdout) {
            Ok(report) => report,
            Err(_) => {
                return Ok(Err(format!(
                    "llmlint lint exited {} with no JSON report: {}",
                    out.code
                        .map_or("by a signal".to_string(), |c| c.to_string()),
                    out.stderr.trim()
                )))
            }
        };
        let Some(warnings) = report.get("warnings") else {
            return Err(
                self.too_old("the `lint --format json` report's top-level `warnings` array")
            );
        };
        let field = |what: &str| {
            report
                .get(what)
                .cloned()
                .unwrap_or(Value::Array(Vec::new()))
        };
        let malformed = |what: &str, e: serde_json::Error| Error::Llmlint {
            command: "lint".to_string(),
            cwd: snapshot.to_path_buf(),
            reason: format!("llmlint's report has malformed `{what}`: {e}"),
        };
        let rules: Vec<RuleResult> =
            serde_json::from_value(field("rules")).map_err(|e| malformed("rules", e))?;
        let errors: Vec<String> = serde_json::from_value(field("errors")).unwrap_or_default();
        let warnings: Vec<ReportWarning> =
            serde_json::from_value(warnings.clone()).map_err(|e| malformed("warnings", e))?;
        Ok(Ok(LintReport {
            rules,
            errors,
            warnings,
        }))
    }
}
