//! llmlint-test's answers, from its own program: started once for each question, checked
//! against the version of the documents read here, and passed on as it wrote them. This
//! crate links nothing of it, and nothing of llmlint's waits for it.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use llmlint::history::documents::{PruneMode, SessionId, ToolVersion};
use serde::de::DeserializeOwned;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ErrorCode};
use crate::process::{self, NotRun, Said};
use crate::query::{index, Parameters, Removal, Removed};

/// The first llmlint-test whose documents are read here.
pub const MIN_LLMLINT_TEST: &str = "0.2.4";

/// The version of those documents.
const SCHEMA_VERSION: u64 = 1;

/// How long one question may take.
const REQUEST: Duration = Duration::from_secs(30);

/// How long a refresh may take: a plugin's own two minutes, and what ends it.
const REFRESH: Duration = Duration::from_secs(150);

/// The variable naming the llmlint-test to ask.
pub(crate) const VARIABLE: &str = "LLMLINT_UI_LLMLINT_TEST";

// llmlint: ignore-block[invalid_states_unrepresentable] `TestProgram` is a contract shared with the servers being written against it, and every other text here is llmlint-test's own vocabulary (its settings, ids, statuses, dates): this crate links none of it, passes each on as one argument, and llmlint-test alone knows and says which are none of its
/// Where llmlint-test is, and the settings it is asked with (`path=value`, each given it
/// as its own `--set`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestProgram {
    /// Where `LLMLINT_UI_LLMLINT_TEST` says, else on `PATH`.
    Found { set: Vec<String> },
    /// This program.
    At { program: PathBuf, set: Vec<String> },
    /// Nowhere: its routes answer as where it is not installed.
    Off,
}

impl Default for TestProgram {
    fn default() -> Self {
        TestProgram::Found { set: Vec::new() }
    }
}

/// Whether llmlint-test can be asked: `GET /tests`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestAvailability {
    Available {
        /// The version it says it is, where it says one.
        version: Option<String>,
    },
    Absent,
    /// It is there, and its documents are of a version not read here:
    /// [`MIN_LLMLINT_TEST`] or later is needed.
    Unreadable {
        version: Option<String>,
    },
}

/// `{state, version, needs}`, every member always there.
impl Serialize for TestAvailability {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (state, version, needs) = match self {
            TestAvailability::Available { version } => ("available", version.as_ref(), None),
            TestAvailability::Absent => ("absent", None, None),
            TestAvailability::Unreadable { version } => {
                ("unreadable", version.as_ref(), Some(MIN_LLMLINT_TEST))
            }
        };
        let mut availability = serializer.serialize_struct("TestAvailability", 3)?;
        availability.serialize_field("state", state)?;
        availability.serialize_field("version", &version)?;
        availability.serialize_field("needs", &needs)?;
        availability.end()
    }
}

/// One case of one suite run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestRunRef {
    /// The suite run's id.
    pub suite: String,
    /// The case's name.
    pub case: String,
}

/// What to narrow a list of llmlint-test's to, each being its command's filter of that
/// name and refused by it where that question takes none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestQuery {
    pub repository: Vec<String>,
    pub discovered_by: Option<String>,
    pub rule: Vec<String>,
    pub status: Vec<String>,
    pub as_expected: Option<String>,
    pub search: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub sort: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<NonZeroU32>,
}

// llmlint: ignore-end[invalid_states_unrepresentable]

impl TestQuery {
    fn flags(&self) -> Vec<String> {
        let limit = self.limit.map(|limit| limit.to_string());
        let once = [
            ("discovered-by", &self.discovered_by),
            ("as-expected", &self.as_expected),
            ("search", &self.search),
            ("since", &self.since),
            ("until", &self.until),
            ("sort", &self.sort),
            ("cursor", &self.cursor),
            ("limit", &limit),
        ];
        let repeated = [
            ("repository", &self.repository),
            ("rule", &self.rule),
            ("status", &self.status),
        ];
        let once = once
            .into_iter()
            .filter_map(|(name, value)| Some((name, value.as_ref()?)));
        let repeated = repeated
            .into_iter()
            .flat_map(|(name, values)| values.iter().map(move |value| (name, value)));
        repeated
            .chain(once)
            .map(|(name, value)| format!("--{name}={value}"))
            .collect()
    }
}

// llmlint: ignore-block[invalid_states_unrepresentable] the ids and names here are llmlint-test's own, which this crate links none of and which it alone can refuse
/// A question for llmlint-test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Question {
    Suites(TestQuery),
    Suite(String),
    Cases(TestQuery),
    Case(String, TestQuery),
    Evaluations(TestQuery),
    Run(TestRunRef),
    Session(SessionId),
    Diff(TestRunRef),
    Conversation(TestRunRef, u32),
    Usage,
    Prune(Removal),
}

// llmlint: ignore-end[invalid_states_unrepresentable]

impl Question {
    /// Its arguments, everything of the caller's own behind a flag's `=` or after `--`,
    /// so that none reads as a flag.
    fn arguments(&self) -> Vec<String> {
        let (question, flags, named): (_, _, Vec<String>) = match self {
            Question::Suites(query) => ("suites", query.flags(), vec![]),
            Question::Suite(id) => ("suite", vec![], vec![id.clone()]),
            Question::Cases(query) => ("cases", query.flags(), vec![]),
            Question::Case(name, query) => ("case", query.flags(), vec![name.clone()]),
            Question::Evaluations(query) => ("evaluations", query.flags(), vec![]),
            Question::Run(of) => ("run", vec![], vec![of.suite.clone(), of.case.clone()]),
            Question::Session(session) => (
                "run",
                vec![format!("--session={}", session.as_str())],
                vec![],
            ),
            Question::Diff(of) => ("diff", vec![], vec![of.suite.clone(), of.case.clone()]),
            Question::Conversation(of, index) => (
                "conversation",
                vec![],
                vec![of.suite.clone(), of.case.clone(), index.to_string()],
            ),
            Question::Usage => ("usage", vec![], vec![]),
            Question::Prune(removal) => ("prune", prune_flags(removal), vec![]),
        };
        let mut arguments = vec![question.to_string()];
        arguments.extend(flags);
        if !named.is_empty() {
            arguments.push("--".to_string());
            arguments.extend(named);
        }
        arguments
    }
}

fn prune_flags(removal: &Removal) -> Vec<String> {
    let what = match &removal.what {
        // Before a day is before its first second.
        Removed::Before(at) => format!("--before={}", at.start().as_str()),
        Removed::AllButNewest(count) => format!("--keep={count}"),
    };
    let repository = removal.repository.as_ref();
    let repository = repository.map(|name| format!("--repository={name}"));
    let yes = (removal.mode == PruneMode::Applied).then(|| "--yes".to_string());
    [Some(what), repository, yes]
        .into_iter()
        .flatten()
        .collect()
}

/// A document as llmlint-test wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestDocument(Vec<u8>);

impl TestDocument {
    /// Its JSON, unchanged.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    /// It as a type of the caller's own.
    pub fn read<T: DeserializeOwned>(&self) -> Result<T, ApiError> {
        serde_json::from_slice(&self.0).map_err(|why| {
            ApiError::new(
                ErrorCode::Unreadable,
                format!("llmlint-test answered something else than was asked: {why}"),
            )
        })
    }
}

pub(crate) struct Suites {
    program: TestProgram,
    /// The version of the program last asked for one, and what that program was.
    version: Mutex<Option<(Stamp, String)>>,
}

/// What tells a program apart from the one an update put in its place.
type Stamp = (PathBuf, Option<SystemTime>, u64);

/// What is wrong with an answer, told apart from why a question has none.
enum Refused {
    /// It has no such documents, or of a version not read here.
    Unreadable,
    Error(ApiError),
}

impl Suites {
    pub fn new(program: TestProgram) -> Self {
        Suites {
            program,
            version: Mutex::default(),
        }
    }

    /// The program, where there is one.
    fn installed(&self) -> Option<(PathBuf, &[String])> {
        let (named, set) = match &self.program {
            TestProgram::Off => return None,
            TestProgram::At { program, set } => (Some(program.clone()), set),
            TestProgram::Found { set } => (process::variable(VARIABLE).map(PathBuf::from), set),
        };
        let found = match named {
            Some(program) => program.is_file().then_some(program),
            None => on_path("llmlint-test"),
        };
        Some((found?, set))
    }

    fn run(program: &PathBuf, arguments: &[String], within: Duration) -> Result<Said, ApiError> {
        let mut command = Command::new(program);
        command.args(arguments).stdin(Stdio::null());
        process::run(&mut command, within).map_err(|why| match why {
            NotRun::TimedOut => ApiError::new(
                ErrorCode::TimedOut,
                format!(
                    "llmlint-test gave no answer within {} seconds",
                    within.as_secs()
                ),
            ),
            NotRun::NotStarted(why) => ApiError::new(
                ErrorCode::Failed,
                format!("{} could not be started: {why}", program.display()),
            ),
            NotRun::Ended => ApiError::new(ErrorCode::Failed, "llmlint-test was ended"),
        })
    }

    /// `history` and its arguments.
    fn history(arguments: Vec<String>, set: &[String]) -> Vec<String> {
        let mut all = vec!["history".to_string()];
        all.extend(set.iter().map(|set| format!("--set={set}")));
        all.push("--format=json".to_string());
        all.extend(arguments);
        all
    }

    fn answer(&self, question: &Question) -> Result<TestDocument, Refused> {
        let (program, set) = self.installed().ok_or_else(|| {
            let why = "llmlint-test is not installed; install it, or say where it is";
            Refused::Error(ApiError::new(ErrorCode::NotFound, why))
        })?;
        let arguments = Self::history(question.arguments(), set);
        let said = Self::run(&program, &arguments, REQUEST).map_err(Refused::Error)?;
        if !said.succeeded {
            return Err(refusal(&said.errors));
        }
        // Its documents are passed on as they are, and the page holds each to
        // llmlint-test's own schema: here only their version is looked at.
        #[derive(Deserialize)]
        struct Versioned {
            schema_version: u64,
        }
        match serde_json::from_slice(&said.output) {
            Ok(Versioned { schema_version }) if schema_version == SCHEMA_VERSION => {
                Ok(TestDocument(said.output))
            }
            _ => Err(Refused::Unreadable),
        }
    }

    /// llmlint-test's answer to `question`.
    pub fn ask(&self, question: &Question) -> Result<TestDocument, ApiError> {
        self.answer(question).map_err(|refused| match refused {
            Refused::Error(error) => error,
            Refused::Unreadable => ApiError::new(
                ErrorCode::Unreadable,
                format!(
                    "this llmlint-test answers in documents that cannot be read here; those of \
                     {MIN_LLMLINT_TEST} or later can"
                ),
            ),
        })
    }

    pub fn is_installed(&self) -> bool {
        self.installed().is_some()
    }

    pub fn availability(&self) -> Result<TestAvailability, ApiError> {
        let Some((program, _)) = self.installed() else {
            return Ok(TestAvailability::Absent);
        };
        let one = TestQuery {
            limit: NonZeroU32::new(1),
            ..TestQuery::default()
        };
        // Side by side, so that finding both out takes as long as one.
        let (version, answer) = std::thread::scope(|scope| {
            let version = scope.spawn(|| self.version(&program));
            let answer = self.answer(&Question::Suites(one));
            (version.join(), answer)
        });
        let version = version.unwrap_or_default();
        match answer {
            Err(Refused::Error(error)) if error.code == ErrorCode::TimedOut => Err(error),
            Err(Refused::Unreadable) => Ok(TestAvailability::Unreadable { version }),
            // One that refuses this question will say why to each that is asked of it.
            _ => Ok(TestAvailability::Available { version }),
        }
    }

    /// The version `program` says it is, asked once for as long as it is the same file.
    fn version(&self, program: &PathBuf) -> Option<String> {
        let about = std::fs::metadata(program).ok()?;
        let stamp = (program.clone(), about.modified().ok(), about.len());
        let mut known = self.version.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((of, version)) = known.as_ref() {
            if *of == stamp {
                return Some(version.clone());
            }
        }
        let said = Self::run(program, &["--version".to_string()], REQUEST).ok()?;
        let text = String::from_utf8(said.output).ok()?;
        let last = said
            .succeeded
            .then(|| text.split_whitespace().next_back())??;
        let version = ToolVersion::try_from(last.to_string()).ok()?;
        let version = version.as_str().to_string();
        *known = Some((stamp, version.clone()));
        Some(version)
    }

    /// Have llmlint-test ask its own discovery plugins.
    pub fn refresh(&self) {
        if let Some((program, set)) = self.installed() {
            // Whatever is wrong with a plugin is in the next answer.
            let _ = Self::run(
                &program,
                &Self::history(vec!["refresh".into()], set),
                REFRESH,
            );
        }
    }
}

/// `name` as `PATH` finds it.
fn on_path(name: &str) -> Option<PathBuf> {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|directory| directory.join(&name))
        .find(|program| program.is_file())
}

/// What the words llmlint-test ended with say is wrong. They are its own; the suite in
/// `tests/api` holds the built llmlint-test to those told apart here.
fn refusal(errors: &str) -> Refused {
    let said = errors.trim();
    if let Some(usage) = said.strip_prefix("error: ") {
        if usage.starts_with("unrecognized subcommand") {
            return Refused::Unreadable;
        }
        let what = usage.split("\n\n").next().unwrap_or(usage);
        return Refused::Error(ApiError::new(ErrorCode::BadQuery, what.trim()));
    }
    // A warning may stand before it.
    let message = said
        .rsplit("llmlint-test: ")
        .next()
        .filter(|message| !message.is_empty())
        .unwrap_or("llmlint-test failed and said nothing");
    let starts = |words: &[&str]| words.iter().any(|words| message.starts_with(words));
    let missing = [
        "no suite run ",
        "no case ",
        "no test kept ",
        "no kept lint run ",
    ];
    let code = if message.contains(" is no cursor of this list") {
        ErrorCode::BadCursor
    } else if starts(&missing) || message.contains(" ran no case ") {
        ErrorCode::NotFound
    } else if starts(&["no discovery plugin is registered"])
        || message.contains(" have a case ")
        || message.contains(" rules are named ")
    {
        ErrorCode::BadQuery
    } else {
        ErrorCode::Failed
    };
    Refused::Error(ApiError::new(code, message))
}

pub(crate) fn filters(from: &mut Parameters) -> Result<TestQuery, ApiError> {
    let limit = from.one("limit")?.map(|text| {
        let limit = text.parse::<NonZeroU32>();
        limit.map_err(|_| ApiError::query("limit", format!("{text:?} is no number of rows")))
    });
    Ok(TestQuery {
        repository: from.all("repository"),
        discovered_by: from.one("discovered_by")?,
        rule: from.all("rule"),
        status: from.all("status"),
        as_expected: from.one("as_expected")?,
        search: from.one("search")?,
        since: from.one("since")?,
        until: from.one("until")?,
        sort: from.one("sort")?,
        cursor: from.one("cursor")?,
        limit: limit.transpose()?,
    })
}

/// A route whose question llmlint-test answers, under `/tests`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TestRoute {
    Suites,
    Suite,
    Cases,
    Case,
    Evaluations,
    Run,
    Diff,
    Conversation,
    Usage,
}

impl TestRoute {
    pub const ALL: [TestRoute; 9] = [
        TestRoute::Suites,
        TestRoute::Suite,
        TestRoute::Cases,
        TestRoute::Case,
        TestRoute::Evaluations,
        TestRoute::Run,
        TestRoute::Diff,
        TestRoute::Conversation,
        TestRoute::Usage,
    ];

    pub fn path(self) -> &'static str {
        match self {
            TestRoute::Suites => "/tests/suites",
            TestRoute::Suite => "/tests/suite",
            TestRoute::Cases => "/tests/cases",
            TestRoute::Case => "/tests/case",
            TestRoute::Evaluations => "/tests/evaluations",
            TestRoute::Run => "/tests/run",
            TestRoute::Diff => "/tests/diff",
            TestRoute::Conversation => "/tests/conversation",
            TestRoute::Usage => "/tests/usage",
        }
    }
}

/// The question `route` asks with `from`.
pub(crate) fn question(route: TestRoute, mut from: Parameters) -> Result<Question, ApiError> {
    let of = |from: &mut Parameters| {
        Ok::<_, ApiError>(TestRunRef {
            suite: from.needed("suite")?,
            case: from.needed("case")?,
        })
    };
    let question = match route {
        TestRoute::Suites => Question::Suites(filters(&mut from)?),
        TestRoute::Suite => Question::Suite(from.needed("id")?),
        TestRoute::Cases => Question::Cases(filters(&mut from)?),
        TestRoute::Case => Question::Case(from.needed("name")?, filters(&mut from)?),
        TestRoute::Evaluations => Question::Evaluations(filters(&mut from)?),
        TestRoute::Run => Question::Run(of(&mut from)?),
        TestRoute::Diff => Question::Diff(of(&mut from)?),
        TestRoute::Conversation => Question::Conversation(of(&mut from)?, index(&mut from)?),
        TestRoute::Usage => Question::Usage,
    };
    from.done()?;
    Ok(question)
}
