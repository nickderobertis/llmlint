//! llmlint-test: tests for llmlint rules, checked against registered commits.
//!
//! Each case names a commit and what today's rules should say about its own
//! change. A case runs on a temporary snapshot of the commit's parent with
//! today's instruction files and llmlint configs laid over it at their
//! historical places, then the commit's change applied, so llmlint judges
//! exactly that change under today's rules. The user's checkout is never
//! touched.
//!
//! The SDK is the CLI: every command is a [`Request`] (the CLI parses its
//! arguments into one) and every option means the same in both. Settings
//! resolve CLI/SDK (`set`) over the environment (`LLMLINT_TEST_*`) over the
//! settings file over the user-level one over the default. [`History`] asks about
//! past suite runs.
//!
//! ```no_run
//! use llmlint_test::{Options, SuiteRequest};
//! let report = llmlint_test::run(&SuiteRequest {
//!     options: Options::default(),
//!     cases: vec![],
//!     deny_warnings: true,
//!     all_rules: false,
//! })?;
//! assert!(report.ok);
//! # Ok::<(), llmlint_test::Error>(())
//! ```

pub mod at;
pub mod carry;
pub mod cases;
pub mod cli;
pub mod documents;
mod error;
pub mod examples;
pub mod history;
pub mod judge;
mod links;
pub mod llmlint;
pub mod locate;
pub mod names;
pub mod patch;
pub mod place;
mod process;
pub mod repo;
pub mod report;
pub mod settings;
pub mod suite;
pub mod validate;
mod worktree;

use std::collections::BTreeMap;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use documents::DocumentName;
pub use error::{Error, IoAction, Program, Result};
pub use examples::Examples;
pub use history::{History, HistoryAnswer, HistoryRequest};
use names::{CaseName, PullRequest, RuleName};
pub use report::SuiteReport;
pub use suite::Registered;

/// The package name the binary reports.
pub const NAME: &str = env!("CARGO_PKG_NAME");

/// The package version the binary reports.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The `--version` line: the package name and version.
pub fn version_line() -> String {
    format!("{NAME} {VERSION}")
}

/// What every command takes: where it runs and the settings layers above the
/// environment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Options {
    /// The working directory (default: the process's), inside the repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    /// The settings file (default: `llmlint-test.yaml` in the working
    /// directory, when present).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<PathBuf>,
    /// Setting assignments, `path=value`, applied in order over every other
    /// layer (the CLI's `--set`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<String>,
}

impl Options {
    fn context(&self) -> Result<suite::Context> {
        let cwd = match &self.cwd {
            Some(cwd) => cwd.clone(),
            None => std::env::current_dir()
                .map_err(|e| Error::io(crate::error::IoAction::Read, ".", e))?,
        };
        check_environment()?;
        suite::Context::load(
            &cwd,
            self.config.as_deref(),
            &|name| std::env::var(name).ok(),
            &self.set,
        )
    }
}

/// Names the llmlint-test an SDK runs (`sdks/`). It is no setting, and whoever sets it
/// for a whole shell runs llmlint-test there too.
const SDK_PROGRAM: &str = "LLMLINT_TEST_BIN";

/// Refuse what the environment holds under the settings' prefix that no setting
/// reads: a variable naming none is a misspelling, refused as `--set` refuses one,
/// and one that is not UTF-8 is never read as unset.
fn check_environment() -> Result<()> {
    let known = settings::paths();
    let names: BTreeMap<String, &String> = known
        .keys()
        .map(|path| (settings::env_name(path), path))
        .collect();
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy();
        let known = names.contains_key(name.as_ref()) || name == SDK_PROGRAM;
        if name.starts_with(settings::ENV_PREFIX) && !known {
            return Err(Error::Setting {
                setting: name.into_owned(),
                reason: format!(
                    "no such setting; the variables are {}",
                    names.keys().cloned().collect::<Vec<_>>().join(", ")
                ),
            });
        }
    }
    for (name, path) in &names {
        if let Err(std::env::VarError::NotUnicode(_)) = std::env::var(name) {
            return Err(Error::Setting {
                setting: format!("{name} ({path})"),
                reason: "its value is not UTF-8".to_string(),
            });
        }
    }
    Ok(())
}

/// `register <commit>`: add a case for a commit, refused as a case on it
/// would be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegisterRequest {
    /// Where it runs, and the settings.
    #[serde(flatten)]
    pub options: Options,
    /// The commit: any revision naming a commit in HEAD's history, or in the
    /// pull request's.
    pub commit: String,
    /// The number of the pull request, on `origin`'s host, whose history holds
    /// the commit (default: HEAD's history does).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<PullRequest>,
    /// The case's name (default: from the commit's subject).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<CaseName>,
    /// The case file to add it to (default: `llmlint-tests/cases.yaml` beside
    /// the settings file).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
}

/// `check` or `run` over a suite.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuiteRequest {
    /// Where it runs, and the settings.
    #[serde(flatten)]
    pub options: Options,
    /// Case filters: names, or globs over names. Each must select a case;
    /// none selects every case.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<String>,
    /// Fail on an unacknowledged warning.
    #[serde(default)]
    pub deny_warnings: bool,
    /// Judge every rule llmlint selects, not only the ones each case's
    /// expectations name: `llmlint.rules: all` for this request, over every
    /// settings layer. `check` judges nothing, so it changes nothing there.
    #[serde(default)]
    pub all_rules: bool,
}

/// `examples`: the verdicts the suite's cases expect, as examples to show each
/// rule by. No model is asked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExamplesRequest {
    /// Where it runs, and the settings.
    #[serde(flatten)]
    pub options: Options,
    /// Case filters: names, or globs over names. Each must select a case;
    /// none selects every case.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<String>,
    /// The rules to give examples of; none gives every rule's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule: Vec<RuleName>,
}

/// Which JSON Schema `schema` prints.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SchemaTarget {
    /// The settings file, `llmlint-test.yaml`.
    Config,
    /// A case file.
    Case,
    /// Every document, in one schema (the default).
    #[default]
    Documents,
    /// One document.
    #[serde(untagged)]
    Document(DocumentName),
}

/// `schema [target]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SchemaRequest {
    /// The schema (default: every document's, in one).
    #[serde(default)]
    pub target: SchemaTarget,
}

/// Every command, as the CLI parses it and the SDK takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "command", rename_all = "lowercase")]
pub enum Request {
    /// Add a case for a commit.
    Register(RegisterRequest),
    /// Validate and prepare every selected case, with no model turn.
    Check(SuiteRequest),
    /// Run every selected case.
    Run(SuiteRequest),
    /// Give the suite's cases as examples of their rules.
    Examples(ExamplesRequest),
    /// Ask about past suite runs.
    History(HistoryRequest),
    /// Print a JSON Schema.
    Schema(SchemaRequest),
}

/// What a command returns.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Response {
    /// `register`'s case.
    Registered(Registered),
    /// `check`'s or `run`'s report.
    Report(SuiteReport),
    /// `examples`' document, and the cases left out of it.
    Examples(Examples),
    /// The document that answers `history`'s question.
    History(HistoryAnswer),
    /// `schema`'s schema.
    Schema(Value),
}

impl Response {
    /// The exit code: a report's (1 on a failed, refused or errored case, or a
    /// denied warning), 1 for examples a case was left out of, else 0.
    pub fn exit_code(&self) -> u8 {
        match self {
            Response::Report(report) => report.exit_code(),
            Response::Examples(examples) => examples.exit_code(),
            Response::Registered(_) | Response::History(_) | Response::Schema(_) => 0,
        }
    }
}

impl Request {
    /// Run the command.
    pub fn execute(&self) -> Result<Response> {
        Ok(match self {
            Request::Register(request) => Response::Registered(register(request)?),
            Request::Check(request) => Response::Report(check(request)?),
            Request::Run(request) => Response::Report(run(request)?),
            Request::Examples(request) => Response::Examples(examples(request)?),
            Request::History(request) => Response::History(request.ask()?),
            Request::Schema(request) => Response::Schema(schema(request.target)),
        })
    }
}

/// `register`.
pub fn register(request: &RegisterRequest) -> Result<Registered> {
    let ctx = request.options.context()?;
    suite::register(
        &ctx,
        &request.commit,
        request.pull_request,
        request.name.as_ref(),
        request.file.as_deref(),
    )
}

/// `check`: validate and prepare every selected case, with no model turn.
pub fn check(request: &SuiteRequest) -> Result<SuiteReport> {
    let ctx = request.options.context()?;
    suite::run_suite(
        &ctx,
        report::Mode::Check,
        &request.cases,
        request.deny_warnings,
    )
}

/// `run`: every selected case through llmlint and, for the expectations only a
/// rationale can decide, the judge.
pub fn run(request: &SuiteRequest) -> Result<SuiteReport> {
    let mut ctx = request.options.context()?;
    if request.all_rules {
        ctx.settings.llmlint.rules = settings::RuleSelection::All;
    }
    suite::run_suite(
        &ctx,
        report::Mode::Run,
        &request.cases,
        request.deny_warnings,
    )
}

/// `examples`: the cases as examples of their rules, with no model turn.
pub fn examples(request: &ExamplesRequest) -> Result<Examples> {
    let ctx = request.options.context()?;
    examples::examples(&ctx, &request.cases, &request.rule)
}

/// The JSON Schema of the settings file, a case file, or the documents.
pub fn schema(target: SchemaTarget) -> Value {
    match target {
        SchemaTarget::Config => settings::schema(),
        SchemaTarget::Case => {
            serde_json::to_value(schemars::schema_for!(cases::CaseFile)).expect("schema is JSON")
        }
        SchemaTarget::Documents => documents::bundle(),
        SchemaTarget::Document(name) => documents::schema(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line_names_the_package_and_its_version() {
        assert_eq!(version_line(), format!("llmlint-test {VERSION}"));
    }

    /// The committed schemas are what the types generate; regenerate with
    /// `LLMLINT_UPDATE_SCHEMA=1`.
    #[test]
    fn committed_schemas_match_the_types() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("schemas");
        for (target, file) in [
            (SchemaTarget::Config, "llmlint-test.schema.json"),
            (SchemaTarget::Case, "llmlint-test-case.schema.json"),
        ] {
            let path = dir.join(file);
            let generated = format!(
                "{}\n",
                serde_json::to_string_pretty(&schema(target)).expect("JSON")
            );
            if std::env::var_os("LLMLINT_UPDATE_SCHEMA").is_some() {
                std::fs::create_dir_all(&dir).expect("create schemas/");
                std::fs::write(&path, &generated).expect("write schema");
            }
            let committed = std::fs::read_to_string(&path).unwrap_or_default();
            assert!(
                committed == generated,
                "{} is stale: run `LLMLINT_UPDATE_SCHEMA=1 cargo test -p llmlint-test \
                 --lib committed_schemas` and commit it",
                path.display()
            );
        }
    }
}
