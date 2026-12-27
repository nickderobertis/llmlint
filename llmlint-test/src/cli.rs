//! The command line: clap parses it into the SDK's [`Request`], so every
//! option is the SDK's under the same name. `--format` alone is the CLI's: it
//! chooses how the response is rendered, never what runs.

use std::path::PathBuf;
use std::sync::LazyLock;

use crate::documents::{PruneMode, SuiteId};
use crate::history::query::{
    CaseOfSuite, CaseQuery, CasesQuery, ConversationQuery, DiscoveredByQuery, EvaluationsQuery,
    Moment, PruneQuery, PruneSuites, RepositorySelector, RunQuery, SessionId, SuiteQuery,
    SuitesQuery,
};
use crate::history::{HistoryQuestion, HistoryRequest, RefreshMode};
use crate::names::{CaseName, PullRequest, RuleName};

use clap::builder::{BoolValueParser, PossibleValue, TypedValueParser};
use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::{
    DocumentName, ExamplesRequest, Options, RegisterRequest, Request, SchemaRequest, SchemaTarget,
    SuiteRequest,
};

/// How the response is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// Text for a terminal.
    Human,
    /// The SDK's value, as JSON.
    Json,
}

/// Test llmlint rules against registered commits.
#[derive(Debug, Parser)]
#[command(name = "llmlint-test", version, about, long_about = None)]
pub struct Cli {
    /// The command.
    #[command(subcommand)]
    pub command: Command,
}

/// Where a command runs, and the settings layers above the environment.
#[derive(Debug, Args)]
pub struct Common {
    /// The working directory, inside the repository [default: the current one].
    #[arg(long, global = true)]
    pub cwd: Option<PathBuf>,
    /// The settings file [default: llmlint-test.yaml in the working directory].
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,
    /// Set a setting, `path=value` (repeatable; over the environment and file).
    #[arg(long, global = true, value_name = "PATH=VALUE")]
    pub set: Vec<String>,
    /// How the result is printed.
    #[arg(long, global = true, value_enum, default_value_t = Format::Human)]
    pub format: Format,
}

impl Common {
    fn options(&self) -> Options {
        Options {
            cwd: self.cwd.clone(),
            config: self.config.clone(),
            set: self.set.clone(),
        }
    }
}

/// The commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Add a case for a commit, refused as a case on it would be.
    Register {
        /// The commit: any revision naming a commit in HEAD's history, or in
        /// the pull request's.
        commit: String,
        /// The number of the pull request, on `origin`'s host, whose history
        /// holds the commit [default: HEAD's history does].
        #[arg(long, value_name = "NUMBER")]
        pull_request: Option<PullRequest>,
        /// The case's name [default: from the commit's subject].
        #[arg(long, value_parser = |name: &str| CaseName::try_from(name))]
        name: Option<CaseName>,
        /// The case file [default: llmlint-tests/cases.yaml beside the settings].
        #[arg(long)]
        file: Option<PathBuf>,
        #[command(flatten)]
        common: Common,
    },
    /// Validate and prepare every selected case, with no model turn.
    Check {
        #[command(flatten)]
        suite: SuiteArgs,
    },
    /// Run every selected case.
    Run {
        #[command(flatten)]
        suite: SuiteArgs,
    },
    // llmlint: ignore[new_command_or_client_gets_its_own_project] another command over the one suite, through the same parser, `Request`, settings, validation and llmlint probe as `check` and `run`: a project of its own would depend on all of llmlint-test, and so be selected by whatever selects it
    /// Give each verdict the cases expect as an example of its rule: the
    /// commit's change, and the places and reasons the case holds llmlint to.
    /// No model turn.
    Examples {
        /// Case filters: names, or globs over names [default: every case].
        cases: Vec<String>,
        /// Only this rule's examples (repeatable) [default: every rule's].
        #[arg(long, value_name = "NAME", value_parser = |name: &str| RuleName::try_from(name))]
        rule: Vec<RuleName>,
        #[command(flatten)]
        common: Common,
    },
    // llmlint: ignore[new_command_or_client_gets_its_own_project] the questions about what `run` keeps, read from the same documents and settings by the same parser: a project of its own would depend on all of llmlint-test, and so be selected by whatever selects it
    /// Ask about past suite runs: what each case answered, every time a rule was
    /// judged, and the lint run, diff and conversation behind a verdict.
    History {
        #[command(subcommand)]
        question: Question,
        #[command(flatten)]
        common: HistoryCommon,
    },
    /// Print the JSON Schema of the settings file, a case file, or a document
    /// llmlint-test's suite runs, cases and examples are written in.
    Schema {
        /// Which schema [default: every document's, in one schema whose
        /// `properties` map each name to its type].
        #[arg(value_enum, value_name = "NAME")]
        target: Option<SchemaArg>,
        #[command(flatten)]
        common: Common,
    },
}

/// What every history question takes. It covers every repository, so it has no
/// working directory and reads no project's settings file.
#[derive(Debug, Args)]
pub struct HistoryCommon {
    /// Set a setting, `path=value` (repeatable; over the environment and the
    /// user-level file).
    #[arg(long, global = true, value_name = "PATH=VALUE")]
    pub set: Vec<String>,
    /// Ask the discovery plugins for what is new before answering, as `history refresh`
    /// does. Without it an answer is given at once, from what they gave before.
    #[arg(long, global = true, action = clap::ArgAction::SetTrue,
          value_parser = BoolValueParser::new().map(RefreshMode::from))]
    pub refresh: RefreshMode,
    /// How the answer is printed.
    #[arg(long, global = true, value_enum, default_value_t = Format::Human)]
    pub format: Format,
}

/// `history`'s questions.
#[derive(Debug, Subcommand)]
pub enum Question {
    /// The suite runs, newest first.
    Suites(SuitesQuery),
    /// One suite run, with every case it ran.
    Suite(SuiteQuery),
    /// Every case, those whose newest run was not as expected first.
    Cases(CasesQuery),
    /// One case and its runs.
    Case(CaseQuery),
    /// Every time a test judged one rule.
    Evaluations(EvaluationsQuery),
    /// The lint run behind a case, or the one a judge's oneharness session belongs to.
    Run(RunArgs),
    /// The change a case's lint run judged, with its text.
    Diff(CaseOfSuite),
    /// One whole transcript of a case's lint run.
    Conversation(ConversationQuery),
    /// How much disk suite runs take, and whose they are.
    Usage,
    /// Remove suite runs and their lint runs. Says what it would remove, and removes
    /// nothing, until given `--yes`.
    Prune(PruneArgs),
    /// Ask every discovery plugin for what is new since it was last asked, all side by
    /// side, and say how each one stands.
    Refresh(DiscoveredByQuery),
}

/// `history run`'s arguments: a case, or a session.
#[derive(Debug, Args)]
pub struct RunArgs {
    /// The suite run's id.
    #[arg(value_name = "SUITE", required_unless_present = "session", requires = "case",
          value_parser = |id: &str| SuiteId::try_from(id.to_string()))]
    pub suite: Option<SuiteId>,
    /// The case's name.
    #[arg(value_name = "CASE", value_parser = |name: &str| CaseName::try_from(name))]
    pub case: Option<CaseName>,
    /// The oneharness session a judge answered in, by its name or by the id of one
    /// of its records.
    #[arg(long, value_name = "ID", conflicts_with_all = ["suite", "case"],
          value_parser = |id: &str| SessionId::try_from(id.to_string()))]
    pub session: Option<SessionId>,
}

/// `history prune`'s arguments.
#[derive(Debug, Args)]
#[command(group(clap::ArgGroup::new("which").required(true).args(["before", "keep", "suite"])))]
pub struct PruneArgs {
    /// Suite runs before this day or UTC moment.
    #[arg(long, value_name = "DATE")]
    pub before: Option<Moment>,
    /// All but the newest N suite runs of each repository.
    #[arg(long, value_name = "N")]
    pub keep: Option<usize>,
    /// These suite runs, by id. One that is not there counts as removed.
    #[arg(long, value_name = "ID", num_args = 1..,
          value_parser = |id: &str| SuiteId::try_from(id.to_string()))]
    pub suite: Vec<SuiteId>,
    /// Only this repository's: `host/owner/name`, or its absolute directory where it
    /// has no hosted `origin`.
    #[arg(long, value_name = "REPOSITORY")]
    pub repository: Option<RepositorySelector>,
    /// Remove them. Without it nothing is removed.
    #[arg(long, action = clap::ArgAction::SetTrue,
          value_parser = BoolValueParser::new().map(PruneMode::from))]
    pub yes: PruneMode,
}

impl Question {
    fn into_sdk(self) -> HistoryQuestion {
        match self {
            Question::Suites(query) => HistoryQuestion::Suites(query),
            Question::Suite(query) => HistoryQuestion::Suite(query),
            Question::Cases(query) => HistoryQuestion::Cases(query),
            Question::Case(query) => HistoryQuestion::Case(query),
            Question::Evaluations(query) => HistoryQuestion::Evaluations(query),
            Question::Run(args) => HistoryQuestion::Run(match args {
                RunArgs {
                    session: Some(session),
                    ..
                } => RunQuery::Session { session },
                RunArgs { suite, case, .. } => RunQuery::Case(CaseOfSuite {
                    suite: suite.expect("clap requires a suite run without --session"),
                    case: case.expect("clap requires a case beside a suite run"),
                }),
            }),
            Question::Diff(of) => HistoryQuestion::Diff(of),
            Question::Conversation(query) => HistoryQuestion::Conversation(query),
            Question::Usage => HistoryQuestion::Usage,
            Question::Refresh(query) => HistoryQuestion::Refresh(query),
            Question::Prune(args) => HistoryQuestion::Prune(PruneQuery {
                suites: match (args.before, args.keep) {
                    (Some(moment), _) => PruneSuites::Before(moment),
                    (None, Some(count)) => PruneSuites::Keep(count),
                    (None, None) => PruneSuites::Suite(args.suite),
                },
                repository: args.repository,
                yes: args.yes,
            }),
        }
    }
}

/// `check`'s and `run`'s arguments.
#[derive(Debug, Args)]
pub struct SuiteArgs {
    /// Case filters: names, or globs over names [default: every case].
    pub cases: Vec<String>,
    /// Fail on an unacknowledged warning.
    #[arg(long)]
    pub deny_warnings: bool,
    /// Judge every rule llmlint selects, not only the ones each case expects
    /// (`llmlint.rules=all` for this run; over every settings layer).
    #[arg(long)]
    pub all_rules: bool,
    #[command(flatten)]
    pub common: Common,
}

/// `schema`'s target: `config`, `case`, or a document's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaArg {
    /// The settings file.
    Config,
    /// A case file.
    Case,
    /// A document.
    Document(DocumentName),
}

// By hand: clap's derive takes no variant that wraps another set of names.
impl ValueEnum for SchemaArg {
    fn value_variants<'a>() -> &'a [Self] {
        static ALL: LazyLock<Vec<SchemaArg>> = LazyLock::new(|| {
            [SchemaArg::Config, SchemaArg::Case]
                .into_iter()
                .chain(DocumentName::ALL.iter().copied().map(SchemaArg::Document))
                .collect()
        });
        &ALL
    }

    fn to_possible_value(&self) -> Option<PossibleValue> {
        match self {
            SchemaArg::Config => Some(PossibleValue::new("config").help("The settings file")),
            SchemaArg::Case => Some(PossibleValue::new("case").help("A case file")),
            SchemaArg::Document(name) => name.to_possible_value(),
        }
    }
}

impl Cli {
    /// The SDK request the command line means, and how to print its result.
    pub fn request(self) -> (Request, Format) {
        match self.command {
            Command::Register {
                commit,
                pull_request,
                name,
                file,
                common,
            } => (
                Request::Register(RegisterRequest {
                    options: common.options(),
                    commit,
                    pull_request,
                    name,
                    file,
                }),
                common.format,
            ),
            Command::Check { suite } => {
                let format = suite.common.format;
                (Request::Check(suite.into_request()), format)
            }
            Command::Run { suite } => {
                let format = suite.common.format;
                (Request::Run(suite.into_request()), format)
            }
            Command::Examples {
                cases,
                rule,
                common,
            } => (
                Request::Examples(ExamplesRequest {
                    options: common.options(),
                    cases,
                    rule,
                }),
                common.format,
            ),
            Command::History { question, common } => (
                Request::History(HistoryRequest {
                    set: common.set,
                    refresh: common.refresh,
                    question: question.into_sdk(),
                }),
                common.format,
            ),
            Command::Schema { target, common } => (
                Request::Schema(SchemaRequest {
                    target: match target {
                        None => SchemaTarget::Documents,
                        Some(SchemaArg::Config) => SchemaTarget::Config,
                        Some(SchemaArg::Case) => SchemaTarget::Case,
                        Some(SchemaArg::Document(name)) => SchemaTarget::Document(name),
                    },
                }),
                common.format,
            ),
        }
    }
}

impl SuiteArgs {
    fn into_request(self) -> SuiteRequest {
        SuiteRequest {
            options: self.common.options(),
            cases: self.cases,
            deny_warnings: self.deny_warnings,
            all_rules: self.all_rules,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use clap::CommandFactory;
    use serde_json::Value;

    use super::*;

    /// The CLI's arguments for each command, by the SDK's field names.
    fn cli_fields(name: &str) -> BTreeSet<String> {
        let cli = Cli::command();
        let command = cli.find_subcommand(name).expect("subcommand");
        command
            .get_arguments()
            .map(|arg| arg.get_id().as_str().to_string())
            .filter(|id| !["help", "version", "format"].contains(&id.as_str()))
            .collect()
    }

    /// The SDK request's fields for each command, from its JSON Schema.
    fn sdk_fields(name: &str) -> BTreeSet<String> {
        let schema = serde_json::to_value(schemars::schema_for!(Request)).expect("JSON");
        let variant = schema["oneOf"]
            .as_array()
            .expect("variants")
            .iter()
            .find(|v| v["properties"]["command"]["const"] == name)
            .expect("variant");
        let mut fields = BTreeSet::new();
        let mut collect = |node: &Value| {
            if let Some(properties) = node["properties"].as_object() {
                fields.extend(properties.keys().cloned());
            }
        };
        // `#[serde(flatten)]` inlines `Options`' fields into each variant.
        collect(variant);
        fields.remove("command");
        fields
    }

    /// The CLI's commands, from clap.
    fn cli_commands() -> BTreeSet<String> {
        Cli::command()
            .get_subcommands()
            .map(|c| c.get_name().to_string())
            .filter(|name| name != "help")
            .collect()
    }

    /// The SDK's operations: the `Request` variants, from its JSON Schema.
    fn sdk_operations() -> BTreeSet<String> {
        let schema = serde_json::to_value(schemars::schema_for!(Request)).expect("JSON");
        schema["oneOf"]
            .as_array()
            .expect("variants")
            .iter()
            .map(|v| {
                v["properties"]["command"]["const"]
                    .as_str()
                    .expect("a tagged variant")
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn every_cli_command_is_an_sdk_operation_and_every_operation_a_command() {
        assert_eq!(cli_commands(), sdk_operations());
    }

    #[test]
    fn every_cli_option_is_an_sdk_field_and_every_sdk_field_a_cli_option() {
        // `history`'s options are each question's own, held below.
        for name in cli_commands().iter().filter(|name| *name != "history") {
            let name = name.as_str();
            let cli = cli_fields(name);
            let mut sdk = sdk_fields(name);
            if name == "schema" {
                // `schema` reads no settings; its CLI accepts the global options
                // every command shares, which it ignores.
                sdk.extend(["cwd", "config", "set"].map(String::from));
            }
            assert_eq!(cli, sdk, "`{name}`: CLI options vs SDK request fields");
        }
    }

    /// Every question with every option it takes, each of which reaches the SDK's
    /// request under its own name, and comes back from the request's JSON.
    #[test]
    fn every_history_option_is_in_the_sdk_request_it_parses_into() {
        const CASE_FILTERS: &str = "--repository github.example.com/acme/shop --status failed \
             --as-expected no --discovered-by archive --since 2026-07-01 --until 2026-07-02T10:00:00Z --cursor c --limit 5";
        let questions = [
            (
                "suites",
                format!("{CASE_FILTERS} --rule r --search x --sort oldest"),
            ),
            ("suite", "20260706T101500Z-a1b2c".to_string()),
            (
                "cases",
                format!("{CASE_FILTERS} --rule r --search x --sort name"),
            ),
            ("case", format!("a-case {CASE_FILTERS} --sort oldest")),
            (
                "evaluations",
                format!("{CASE_FILTERS} --rule local:/a.yml#r --search x --sort oldest"),
            ),
            ("run", "20260706T101500Z-a1b2c a-case".to_string()),
            ("run", "--session judge-1".to_string()),
            ("diff", "20260706T101500Z-a1b2c a-case".to_string()),
            (
                "conversation",
                "20260706T101500Z-a1b2c a-case 1".to_string(),
            ),
            ("usage", String::new()),
            ("refresh", "--discovered-by archive".to_string()),
            (
                "prune",
                "--before 2026-07-01 --repository /srv/shop --yes".to_string(),
            ),
            ("prune", "--keep 3".to_string()),
            ("prune", "--suite a b".to_string()),
        ];
        let cli = Cli::command();
        let history = cli.find_subcommand("history").expect("subcommand");
        let mut reached: BTreeSet<(String, String)> = BTreeSet::new();
        for (question, args) in &questions {
            let line = ["llmlint-test", "history", question]
                .into_iter()
                .chain(args.split_whitespace())
                .chain(["--set", "history.dir=/srv/x", "--refresh"]);
            let (request, _) = Cli::try_parse_from(line)
                .unwrap_or_else(|e| panic!("{question} {args}: {e}"))
                .request();
            let json = serde_json::to_value(&request).expect("JSON");
            assert_eq!(json["command"], "history");
            assert_eq!(json["question"], *question);
            assert_eq!(json["refresh"], true);
            for member in json.as_object().expect("an object").keys() {
                reached.insert((question.to_string(), member.clone()));
            }
            let parsed: Request = serde_json::from_value(json).expect("round-trips");
            assert_eq!(parsed, request, "{question} {args}");
        }
        for question in history.get_subcommands().filter(|q| q.get_name() != "help") {
            let options = question.get_arguments().map(|arg| arg.get_id().as_str());
            for option in options.filter(|id| !["help", "version"].contains(id)) {
                let place = (question.get_name().to_string(), option.to_string());
                assert!(reached.contains(&place), "{place:?} reaches no request");
            }
        }
    }

    #[test]
    fn the_command_line_parses_into_the_sdk_request() {
        let cli = Cli::try_parse_from([
            "llmlint-test",
            "run",
            "a",
            "b*",
            "--deny-warnings",
            "--all-rules",
            "--cwd",
            "repo",
            "--set",
            "max_parallel=1",
            "--format",
            "json",
        ])
        .expect("parses");
        let (request, format) = cli.request();
        assert_eq!(format, Format::Json);
        assert_eq!(
            request,
            Request::Run(SuiteRequest {
                options: Options {
                    cwd: Some("repo".into()),
                    config: None,
                    set: vec!["max_parallel=1".into()],
                },
                cases: vec!["a".into(), "b*".into()],
                deny_warnings: true,
                all_rules: true,
            })
        );
        let cli = Cli::try_parse_from([
            "llmlint-test",
            "register",
            "HEAD~1",
            "--name",
            "n",
            "--pull-request",
            "12",
        ])
        .expect("parses");
        let (request, _) = cli.request();
        let json = serde_json::to_value(&request).expect("JSON");
        assert_eq!(
            json,
            serde_json::json!({
                "command": "register", "commit": "HEAD~1", "pull_request": 12, "name": "n"
            })
        );
        let parsed: Request = serde_json::from_value(json).expect("round-trips");
        assert_eq!(parsed, request);
    }
}
