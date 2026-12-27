//! The llmlint under test, driven as a user drives it: its `--version`, its
//! `config --sources` and `fingerprint --format json` in the user's checkout
//! (what today's resolution reads), its `rules --all` there (the rules'
//! ids), `lint --diff` in each snapshot, and `history` over the lint runs kept.
//!
//! What this reads is detected by what the binary supports, never by its
//! version number, so a workspace-built llmlint passes before its release.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::at::Range;
use crate::documents::{FilePath, RepositoryId, RuleId, RunId, SchemaVersion, ToolVersion};
use crate::error::{Error, Program, Result};
use crate::history::CheckoutRule;
use crate::names::{FileName, LlmlintVersion, NonBlank, RepoFile, RuleName};
use crate::process;
use crate::report::Cited;

/// A path llmlint reports absolute: one it reports relative is a malformed
/// report, never resolved against llmlint-test's own directory.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "PathBuf")]
pub struct AbsPath(PathBuf);

impl TryFrom<PathBuf> for AbsPath {
    type Error = String;

    fn try_from(path: PathBuf) -> std::result::Result<Self, String> {
        if path.is_absolute() {
            Ok(AbsPath(path))
        } else {
            Err(format!(
                "it names {} by a relative path; llmlint reports its files absolute",
                path.display()
            ))
        }
    }
}

impl std::ops::Deref for AbsPath {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

/// What names a plugin in its `plugins:` list, as llmlint reports it: a
/// local config's or plugin's absolute path, or a remote plugin's `url[@req]`
/// key (which can only name a local file by its absolute path).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum Referrer {
    /// A local file.
    Local(AbsPath),
    /// A remote plugin, by its key.
    Remote(NonBlank),
}

impl TryFrom<String> for Referrer {
    type Error = String;

    fn try_from(text: String) -> std::result::Result<Self, String> {
        const SCHEMES: [&str; 3] = ["http://", "https://", "file://"];
        if SCHEMES.iter().any(|scheme| text.starts_with(scheme)) {
            NonBlank::try_from(text).map(Referrer::Remote)
        } else {
            AbsPath::try_from(PathBuf::from(text)).map(Referrer::Local)
        }
    }
}

/// The first llmlint release with everything llmlint-test reads from it
/// (`lint --unknown-rule-ignores` and the report's `warnings` array, `config
/// --sources`, `fingerprint --format json`, `history prune --run` and
/// `--no-discovery`). Support is still detected by capability (a workspace-built
/// llmlint passes before its release); this is the floor stated to users, and the
/// one place it is stated: the `llmlint-test-cli` wheel's `llmlint-cli` dependency
/// is held to it by a test.
pub const MIN_LLMLINT: &str = "0.4.27";

/// The llmlint the settings name, probed for what llmlint-test reads.
#[derive(Debug, Clone)]
pub struct Llmlint {
    /// The binary, as configured or as found.
    pub bin: NonBlank,
    /// What `llmlint --version` printed.
    pub version: LlmlintVersion,
    /// PATH for every llmlint run, when llmlint-test found oneharness beside
    /// itself, where llmlint looking on PATH would not.
    path: Option<OsString>,
}

/// One entry of `llmlint config --sources`'s `local_files`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LocalFile {
    /// An llmlint config file.
    Config {
        /// Absolute path.
        path: AbsPath,
        /// Found by its directory, rather than named by `--config`.
        discovered: bool,
    },
    /// A local file a config's `plugins:` entry loads.
    Plugin {
        /// Absolute path.
        path: AbsPath,
        /// What names it in its `plugins:` list.
        referenced_by: Referrer,
        /// The `plugins:` entry as written.
        reference: NonBlank,
    },
}

/// What today's llmlint resolution reads, from the user's checkout.
#[derive(Debug, Clone, Default)]
pub struct Today {
    /// Every rule today's configs declare, with its own `rationale` setting.
    pub rules: BTreeMap<RuleName, Option<bool>>,
    /// The run's `rationales` setting after the config and environment layers.
    pub rationales: Option<bool>,
    /// Every local file the config load read.
    pub local_files: Vec<LocalFile>,
    /// The file names llmlint's nested discovery looks for.
    pub config_names: Vec<FileName>,
    /// The merged `oneharness.config` entries, as written.
    pub oneharness_config: Vec<NonBlank>,
    /// Every oneharness config file the judge run would read, absolute.
    pub oneharness_files: Vec<AbsPath>,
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
    pub name: RuleName,
    /// What llmlint decided.
    pub outcome: LintOutcome,
    /// The representative rationale: for a multi-judge rule, llmlint's vote
    /// takes one from a judge that gave one. A blank one is none.
    #[serde(default, deserialize_with = "blank_as_none")]
    pub rationale: Option<NonBlank>,
    /// Where it was violated.
    #[serde(default)]
    violations: Vec<Violation>,
}

/// One violation, whose place a judge may leave out or misname.
#[derive(Debug, Clone, Deserialize)]
struct Violation {
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    line: Option<u64>,
    #[serde(default)]
    end_line: Option<u64>,
}

impl Violation {
    /// The lines it names; `None` without both a file and a line. An end
    /// before its line is no end.
    fn cited(&self) -> Option<Cited> {
        let first = NonZeroU64::new(self.line?)?;
        let last = self.end_line.and_then(NonZeroU64::new).unwrap_or(first);
        Some(Cited {
            file: FilePath::try_from(self.file.clone()?).ok()?,
            range: Range::lines(first, last).or_else(|| Range::lines(first, first))?,
        })
    }
}

/// Every rule in force in a checkout, as `rules --all` gives them.
#[derive(Debug, Clone)]
pub struct Declared {
    /// The checkout's hosted repository.
    pub repository: Option<RepositoryId>,
    /// Each rule's id.
    pub ids: BTreeMap<RuleName, RuleId>,
}

/// The user's checkout as `rules --all` describes it.
#[derive(Debug, Deserialize)]
pub(crate) struct Checkout {
    #[serde(rename = "schema_version")]
    _version: SchemaVersion,
    pub repository: Option<RepositoryId>,
    pub rules: Vec<CheckoutRule>,
}

/// The parts of the `rule-set` document llmlint-test reads.
#[derive(Debug, Deserialize)]
struct RuleSet {
    #[serde(rename = "schema_version")]
    _version: SchemaVersion,
    repository: Option<RepositoryId>,
    rules: Vec<RuleSetEntry>,
}

#[derive(Debug, Deserialize)]
struct RuleSetEntry {
    id: RuleId,
    name: RuleName,
}

/// One entry of the report's `warnings` array.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind")]
pub enum ReportWarning {
    /// An inline ignore directive naming a rule no loaded config declares.
    #[serde(rename = "unknown-rule-ignore")]
    UnknownRuleIgnore {
        /// The file, relative to the snapshot.
        path: RepoFile,
        /// The directive's line, counted from 1.
        line: std::num::NonZeroU64,
        /// The undeclared rule, as the directive writes it: llmlint warns
        /// only of a well-formed rule name.
        rule: RuleName,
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
    /// The id llmlint kept the run under, when it did.
    #[serde(default)]
    pub history_id: Option<RunId>,
    /// What llmlint said beside the report.
    #[serde(skip)]
    pub stderr: String,
}

/// How the lint runs of a kept suite run are recorded.
pub(crate) struct Kept {
    /// The arguments that say where and how.
    pub args: Vec<String>,
    /// The stdin each llmlint gets.
    pub stdin: Stdio,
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
    config_names: Vec<FileName>,
    config: MergedConfig,
}

#[derive(Debug, Deserialize)]
struct MergedConfig {
    rules: Vec<ConfigRule>,
    #[serde(default)]
    rationales: Option<bool>,
    /// Always reported, its `config` list empty when no config names one; a
    /// missing or `null` one is a malformed report.
    oneharness: OneharnessSection,
}

#[derive(Debug, Deserialize)]
struct ConfigRule {
    name: RuleName,
    #[serde(default)]
    rationale: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct OneharnessSection {
    config: Vec<NonBlank>,
}

#[derive(Debug, Deserialize)]
struct Fingerprint {
    oneharness_config_files: Option<Vec<AbsPath>>,
}

/// An optional text, with a blank one read as absent. llmlint passes its
/// judge's rationale through verbatim, and a judge may answer with an empty
/// one: that is no rationale, which a rationale expectation then reports as
/// "llmlint gave no rationale" (journey
/// `rationale_expectations_with_nothing_to_judge_or_a_failing_judge`), never
/// a malformed report.
fn blank_as_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<NonBlank>, D::Error> {
    let text: Option<String> = Option::deserialize(deserializer)?;
    Ok(text.and_then(|text| NonBlank::try_from(text).ok()))
}

impl RuleResult {
    /// Whether the rule was judged: it passed or failed.
    pub fn judged(&self) -> bool {
        matches!(self.outcome, LintOutcome::Pass | LintOutcome::Fail)
    }

    /// Every place its violations name.
    pub fn cited(&self) -> Vec<Cited> {
        self.violations
            .iter()
            .filter_map(Violation::cited)
            .collect()
    }
}

fn run<S: AsRef<OsStr>>(
    bin: &str,
    args: &[S],
    cwd: &Path,
    path: Option<&OsStr>,
    stdin: Stdio,
) -> Result<process::Output> {
    let env: Vec<(&str, &OsStr)> = path.iter().map(|path| ("PATH", *path)).collect();
    process::run_with_stdin(Program::Llmlint, bin, args, cwd, &env, stdin)
}

const RULES: [&str; 4] = ["rules", "--all", "--format", "json"];

fn rules_failed(root: &Path, reason: String) -> Error {
    Error::Llmlint {
        command: command_line(&RULES),
        cwd: root.to_path_buf(),
        reason,
    }
}

fn command_line(args: &[&str]) -> String {
    args.join(" ")
}

impl Llmlint {
    /// The llmlint `bin` names, asked for its version from `cwd`.
    ///
    /// `path`, when set, is the PATH every llmlint run gets.
    pub fn at(bin: &NonBlank, path: Option<OsString>, cwd: &Path) -> Result<Llmlint> {
        let failed = |reason: String| Error::Llmlint {
            command: "--version".to_string(),
            cwd: cwd.to_path_buf(),
            reason,
        };
        let out = run(bin, &["--version"], cwd, path.as_deref(), Stdio::null())?;
        if out.code != Some(0) {
            return Err(failed(out.stderr.trim().to_string()));
        }
        Ok(Llmlint {
            bin: bin.clone(),
            version: LlmlintVersion::try_from(out.stdout.trim()).map_err(failed)?,
            path,
        })
    }

    /// Probe the llmlint `bin` names, from `cwd`: its version, and that `lint`
    /// has `--unknown-rule-ignores`.
    pub fn probe(bin: &NonBlank, path: Option<OsString>, cwd: &Path) -> Result<Llmlint> {
        let llmlint = Llmlint::at(bin, path, cwd)?;
        if !llmlint
            .help(&["lint"], cwd)?
            .contains("--unknown-rule-ignores")
        {
            return Err(llmlint.too_old(
                "`lint --unknown-rule-ignores` and the JSON report's `warnings` array it adds",
            ));
        }
        Ok(llmlint)
    }

    /// Hold this llmlint to what keeping and removing lint runs needs.
    pub(crate) fn check_history(&self, cwd: &Path) -> Result<()> {
        // An older llmlint takes `prune` for the id of a run, and prints the help of
        // `history` itself.
        let help = self.help(&["history", "prune"], cwd)?;
        match ["--run", "--no-discovery"]
            .iter()
            .all(|flag| help.contains(flag))
        {
            true => Ok(()),
            false => Err(self.too_old("`history prune --run` and `--no-discovery`")),
        }
    }

    fn help(&self, command: &[&str], cwd: &Path) -> Result<String> {
        let args = [command, &["--help"]].concat();
        let help = self.run(&args, cwd)?;
        if help.code != Some(0) {
            return Err(Error::Llmlint {
                command: command_line(&args),
                cwd: cwd.to_path_buf(),
                reason: help.stderr.trim().to_string(),
            });
        }
        Ok(help.stdout)
    }

    /// Its version alone.
    pub(crate) fn release(&self) -> Option<ToolVersion> {
        let version = self.version.strip_prefix("llmlint ")?;
        ToolVersion::try_from(version.to_string()).ok()
    }

    /// `llmlint history` with `args`, from `cwd`: its output, or what it said when it
    /// failed.
    pub(crate) fn history(
        &self,
        args: &[&str],
        cwd: &Path,
    ) -> Result<std::result::Result<String, String>> {
        let out = self.run(&[&["history"], args].concat(), cwd)?;
        Ok(match out.code {
            Some(0) => Ok(out.stdout),
            _ => Err(out.stderr.trim().to_string()),
        })
    }

    fn run<S: AsRef<OsStr>>(&self, args: &[S], cwd: &Path) -> Result<process::Output> {
        run(&self.bin, args, cwd, self.path.as_deref(), Stdio::null())
    }

    fn too_old(&self, missing: &str) -> Error {
        Error::LlmlintTooOld {
            version: self.version.clone(),
            bin: self.bin.to_string(),
            missing: missing.to_string(),
        }
    }

    fn json(&self, args: &[&str], cwd: &Path) -> Result<std::result::Result<Value, String>> {
        let out = self.run(args, cwd)?;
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
            // clap's refusal of an option this llmlint does not have.
            Err(reason) if reason.contains("unexpected argument '--format'") => {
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
        Ok(Today {
            rules,
            rationales: config.config.rationales,
            local_files: config.local_files,
            config_names: config.config_names,
            oneharness_config: config.config.oneharness.config,
            oneharness_files: files,
        })
    }

    /// Every rule in force in the user's checkout `root`, with its id. It asks
    /// no model and starts no harness.
    pub fn declared(&self, root: &Path) -> Result<Declared> {
        let set: RuleSet = self.rule_set(root)?;
        let mut ids = BTreeMap::new();
        for RuleSetEntry { id, name } in set.rules {
            if ids.insert(name.clone(), id).is_some() {
                return Err(rules_failed(
                    root,
                    format!("it declares rule {name:?} twice"),
                ));
            }
        }
        Ok(Declared {
            repository: set.repository,
            ids,
        })
    }

    /// The checkout at `root`, each rule with the file and line that says it.
    pub(crate) fn checkout(&self, root: &Path) -> Result<Checkout> {
        self.rule_set(root)
    }

    fn rule_set<T: serde::de::DeserializeOwned>(&self, root: &Path) -> Result<T> {
        let document = match self.json(&RULES, root)? {
            Ok(document) => document,
            // clap's refusals of a command or option this llmlint does not have.
            Err(reason)
                if reason.contains("unexpected argument '--all'")
                    || reason.contains("unrecognized subcommand 'rules'") =>
            {
                return Err(self.too_old("`rules --all`"))
            }
            Err(reason) => return Err(rules_failed(root, reason)),
        };
        serde_json::from_value(document)
            .map_err(|e| rules_failed(root, format!("its output is malformed: {e}")))
    }

    /// `llmlint lint` over the commit's change in `snapshot`: the diff against
    /// the snapshot's HEAD, named explicitly so a `diff_base` in today's configs
    /// or `LLMLINT_DIFF_BASE` cannot move it, with today's configs discovered in
    /// the tree. `Ok(Err(..))` is a failure of this one case. The run is recorded as
    /// `kept` says, or not at all.
    pub(crate) fn lint(
        &self,
        snapshot: &Path,
        extra: &[String],
        kept: Option<Kept>,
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
            "--progress",
            "never",
            "--color",
            "never",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        args.extend(extra.iter().cloned());
        let kept = kept.unwrap_or_else(|| Kept {
            args: vec!["--no-history".to_string()],
            stdin: Stdio::null(),
        });
        // Last, so that no label among `extra` stands for the suite run's.
        args.extend(kept.args);
        let out = run(&self.bin, &args, snapshot, self.path.as_deref(), kept.stdin)?;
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
        let mut report: LintReport =
            serde_json::from_value(report).map_err(|e| Error::Llmlint {
                command: "lint".to_string(),
                cwd: snapshot.to_path_buf(),
                reason: format!("llmlint's report is malformed: {e}"),
            })?;
        let mut seen = std::collections::BTreeSet::new();
        if let Some(twice) = report.rules.iter().find(|r| !seen.insert(&*r.name)) {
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
        report.stderr = out.stderr;
        Ok(Ok(report))
    }
}

#[cfg(test)]
mod tests {
    use super::MIN_LLMLINT;

    /// The `llmlint-test-cli` wheel depends on `llmlint-cli` at exactly the
    /// floor [`MIN_LLMLINT`] states, so `pip install llmlint-test-cli` never
    /// resolves an llmlint too old to run a suite.
    #[test]
    fn the_wheel_depends_on_llmlint_cli_at_the_stated_floor() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("pyproject.toml");
        let text = std::fs::read_to_string(&manifest).expect("read llmlint-test/pyproject.toml");
        let dependencies = regex::Regex::new(r#"(?m)^dependencies = \[([^\]]*)\]"#)
            .unwrap()
            .captures(&text)
            .expect("pyproject.toml declares its dependencies on one line")[1]
            .to_string();
        let requirements: Vec<&str> = dependencies
            .split(',')
            .map(|r| r.trim().trim_matches('"'))
            .filter(|r| !r.is_empty())
            .collect();
        assert_eq!(
            requirements,
            [format!("llmlint-cli>={MIN_LLMLINT}")],
            "llmlint-test/pyproject.toml's dependencies drifted from llmlint::MIN_LLMLINT"
        );
    }
}
