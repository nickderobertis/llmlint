//! Case files: the commits a suite registers and what each rule should say
//! about them. A persistence format, versioned by `schema_version: 1`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::at::At;
use crate::error::{Error, Result};
use crate::names::{
    CaseName, CommitId, ExpectationText, Glob, NonBlank, PullRequest, RepoDir, RepoFile, RuleName,
    WarningKey,
};

/// The case-file format's version.
pub const SCHEMA_VERSION: u32 = 1;

/// One case file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    title = "llmlint-test case file",
    description = "Registered commits and what today's llmlint rules should say about each \
                   commit's own change."
)]
pub struct CaseFile {
    /// The format's version; only 1 exists.
    #[schemars(extend("const" = SCHEMA_VERSION))]
    pub schema_version: u32,
    /// The cases, each with a name unique across the suite.
    #[serde(default)]
    pub cases: Vec<Case>,
}

/// One registered commit and its expectations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Case {
    /// The case's name, unique across the suite (a case filter names it).
    pub name: CaseName,
    /// The commit's full id.
    pub commit: CommitId,
    /// The number of the pull request, on the host of the repository's
    /// `origin`, whose history holds the commit: for a commit a squash merge
    /// left out of HEAD's history. Its history is fetched when the clone lacks
    /// it. Absent, the commit must be in HEAD's history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<PullRequest>,
    /// The commit's only parent, as registered; `null` only for a root commit.
    /// A case whose commit's parents are not exactly this is refused. Always
    /// written: a case missing it is refused, never read as a root commit.
    #[serde(deserialize_with = "written")]
    #[schemars(required, schema_with = "optional_commit")]
    pub base: Option<CommitId>,
    /// The commit's subject line, as registered. Optional; used only to name a
    /// likely counterpart when the commit has left the checkout's history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<NonBlank>,
    /// Additions to the settings' `instructions.map` and `instructions.ignore`
    /// for this case alone.
    #[serde(default, skip_serializing_if = "CaseInstructions::is_empty")]
    pub instructions: CaseInstructions,
    /// Warning keys accepted for this case alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acknowledge: Vec<WarningKey>,
    /// What each rule should say about the commit's change.
    #[serde(default)]
    pub expect: Vec<Expectation>,
}

/// A value that must be written, `null` included: serde reads a missing
/// `Option` field as `None` unless the field names its own reader.
fn written<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<CommitId>, D::Error> {
    Option::deserialize(deserializer)
}

/// `base`'s schema: a commit id or `null`.
fn optional_commit(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    generator.subschema_for::<Option<CommitId>>()
}

/// A case's additions to the instruction settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseInstructions {
    /// Current file -> historical directory, over the settings' map.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub map: BTreeMap<RepoFile, RepoDir>,
    /// Globs of current files never carried, beside the settings' globs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore: Vec<Glob>,
}

impl CaseInstructions {
    fn is_empty(&self) -> bool {
        self.map.is_empty() && self.ignore.is_empty()
    }
}

/// One expectation about one rule: what it asks of the rule. A case file
/// writes it as `rule` beside exactly one of [`Ask`]'s keys
/// (`{rule: no_raw_sql, result: fail}`); `Ask` is the one source of those
/// keys and their values, for reading, writing and the JSON Schema alike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expectation {
    /// The rule, as today's configs name it.
    pub rule: RuleName,
    /// What it asks.
    pub ask: Ask,
}

impl<'de> Deserialize<'de> for Expectation {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        use serde::de::Error as _;
        let mut fields = serde_json::Map::<String, serde_json::Value>::deserialize(deserializer)?;
        let rule = fields
            .remove("rule")
            .ok_or_else(|| D::Error::missing_field("rule"))?;
        let rule = RuleName::deserialize(rule).map_err(D::Error::custom)?;
        if fields.len() != 1 {
            return Err(D::Error::custom(format!(
                "an expectation about rule {rule:?} gives exactly one of `result`, `relevant`, \
                 `rationale` and `at`"
            )));
        }
        let ask = Ask::deserialize(serde_json::Value::Object(fields))
            .map_err(|e| D::Error::custom(format!("an expectation about rule {rule:?}: {e}")))?;
        Ok(Expectation { rule, ask })
    }
}

impl Serialize for Expectation {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::{Error as _, SerializeMap as _};
        let ask = match serde_json::to_value(&self.ask).map_err(S::Error::custom)? {
            serde_json::Value::Object(ask) => ask,
            other => return Err(S::Error::custom(format!("an ask wrote {other}, not a key"))),
        };
        let mut map = serializer.serialize_map(Some(1 + ask.len()))?;
        map.serialize_entry("rule", &self.rule)?;
        for (key, value) in &ask {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl JsonSchema for Expectation {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Expectation".into()
    }

    /// [`Ask`]'s schema (one object per key, exactly one key each), with
    /// `rule` added to every one of them.
    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let rule = generator.subschema_for::<RuleName>();
        let mut schema = Ask::json_schema(generator);
        let branches = schema
            .get_mut("oneOf")
            .and_then(serde_json::Value::as_array_mut)
            .expect("an externally tagged enum's schema is a oneOf");
        for branch in branches {
            let branch = branch.as_object_mut().expect("each ask is an object");
            branch
                .get_mut("properties")
                .and_then(serde_json::Value::as_object_mut)
                .expect("each ask has its key's property")
                .insert("rule".to_string(), rule.clone().into());
            branch
                .get_mut("required")
                .and_then(serde_json::Value::as_array_mut)
                .expect("each ask requires its key")
                .insert(0, "rule".into());
        }
        schema.insert(
            "description".to_string(),
            "One expectation about one rule: `rule`, and exactly one of `result`, \
             `relevant`, `rationale` and `at`."
                .into(),
        );
        schema
    }
}

/// A rule's verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// The rule held.
    Pass,
    /// The rule was violated.
    Fail,
}

impl Verdict {
    /// llmlint's outcome for a rule judged with this verdict.
    pub fn outcome(self) -> crate::llmlint::LintOutcome {
        match self {
            Verdict::Pass => crate::llmlint::LintOutcome::Pass,
            Verdict::Fail => crate::llmlint::LintOutcome::Fail,
        }
    }

    /// The word a report uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Fail => "fail",
        }
    }
}

/// What an expectation asks: exactly one key, written as a case file and a
/// report write it (`{"result": "fail"}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    /// The rule was judged and passed or failed. A rule that was not judged
    /// fails this expectation.
    Result(Verdict),
    /// Whether the rule was judged (passed or failed) at all.
    Relevant(bool),
    /// What the rule's rationale should say, decided by a judge. Needs
    /// rationales on for the rule.
    Rationale(ExpectationText),
    /// The place in the commit's change the rule's verdict must be about. Of a
    /// rule that failed, llmlint must name a line of it, beside any others. Of
    /// a rule that passed, a judge decides whether its rationale is about what
    /// stands there, so a rule expected to pass needs rationales on.
    At(At),
}

impl std::fmt::Display for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ask::Result(verdict) => write!(f, "result: {}", verdict.as_str()),
            Ask::Relevant(relevant) => write!(f, "relevant: {relevant}"),
            Ask::Rationale(text) => write!(f, "rationale: {text}"),
            Ask::At(at) => write!(f, "at: {at}"),
        }
    }
}

/// A case with the file it came from.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The case file.
    pub file: PathBuf,
    /// The case.
    pub case: Case,
}

/// Read one case file, holding it to the format.
pub fn read(path: &Path) -> Result<CaseFile> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::File {
        path: path.to_path_buf(),
        reason: e.to_string(),
    })?;
    let file: CaseFile = serde_saphyr::from_str(&text).map_err(|e| Error::File {
        path: path.to_path_buf(),
        reason: e.to_string(),
    })?;
    if file.schema_version != SCHEMA_VERSION {
        return Err(Error::File {
            path: path.to_path_buf(),
            reason: format!(
                "schema_version is {}; only {SCHEMA_VERSION} exists",
                file.schema_version
            ),
        });
    }
    Ok(file)
}

/// Every case file the `globs` select under `root`, sorted, each read and
/// checked, with every case name unique across them. The tree is seen as git
/// sees it: a file git ignores is no case file, as it would be in no clone CI
/// runs. Symlinks are followed: a symlinked case file is read through its link,
/// and one beneath a symlinked directory is found under the link's path.
pub fn discover(root: &Path, globs: &[Glob]) -> Result<Vec<Loaded>> {
    let set = crate::names::glob_set(globs).map_err(|reason| Error::Setting {
        setting: "cases".to_string(),
        reason,
    })?;
    // An unreadable directory would silently shrink the suite.
    let mut files = crate::worktree::files_through_links(root).map_err(|e| Error::File {
        path: root.to_path_buf(),
        reason: format!("cannot list the case files: {e}"),
    })?;
    // The globs are relative to `root`, so they select only files under it.
    files.retain(|file| {
        file.strip_prefix(root)
            .is_ok_and(|relative| set.is_match(relative))
    });
    let mut loaded = Vec::new();
    let mut seen: BTreeMap<CaseName, PathBuf> = BTreeMap::new();
    for file in files {
        for case in read(&file)?.cases {
            if let Some(first) = seen.insert(case.name.clone(), file.clone()) {
                return Err(Error::Case {
                    path: file,
                    case: case.name.clone(),
                    reason: format!("the name is already used in {}", first.display()),
                });
            }
            loaded.push(Loaded {
                file: file.clone(),
                case,
            });
        }
    }
    Ok(loaded)
}

/// Add `case` to the case file at `path`, creating it when absent. An existing
/// file keeps its text, comments included: the case is appended to its
/// `cases` list when that is the file's last key, and the file is rewritten
/// otherwise. A name another case in the file uses is refused.
pub fn add_case(path: &Path, case: &Case) -> Result<()> {
    let single = CaseFile {
        schema_version: SCHEMA_VERSION,
        cases: vec![case.clone()],
    };
    let rendered = serde_saphyr::to_string(&single).map_err(|e| Error::File {
        path: path.to_path_buf(),
        reason: e.to_string(),
    })?;
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| Error::io(crate::error::IoAction::Create, parent, e))?;
        }
        return std::fs::write(path, rendered)
            .map_err(|e| Error::io(crate::error::IoAction::Write, path, e));
    }
    let mut existing = read(path)?;
    if existing.cases.iter().any(|c| c.name == case.name) {
        return Err(Error::Case {
            path: path.to_path_buf(),
            case: case.name.clone(),
            reason: "the name is already used in this file; pass another --name".to_string(),
        });
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| Error::io(crate::error::IoAction::Read, path, e))?;
    // The rendered list items, as they would sit under `cases:`.
    let items = rendered
        .split_once("cases:\n")
        .map(|(_, items)| items.to_string())
        .unwrap_or_default();
    let mut appended = text.clone();
    if !appended.ends_with('\n') {
        appended.push('\n');
    }
    appended.push_str(&items);
    let parses_to_one_more = serde_saphyr::from_str::<CaseFile>(&appended)
        .ok()
        .is_some_and(|file| {
            file.cases.len() == existing.cases.len() + 1 && file.cases.last() == Some(case)
        });
    let text = if parses_to_one_more && !items.is_empty() {
        appended
    } else {
        existing.cases.push(case.clone());
        serde_saphyr::to_string(&existing).map_err(|e| Error::File {
            path: path.to_path_buf(),
            reason: e.to_string(),
        })?
    };
    std::fs::write(path, text).map_err(|e| Error::io(crate::error::IoAction::Write, path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(name: &str) -> Case {
        Case {
            name: CaseName::try_from(name).unwrap(),
            commit: CommitId::try_from("a".repeat(40)).unwrap(),
            pull_request: None,
            base: Some(CommitId::try_from("b".repeat(40)).unwrap()),
            subject: Some(NonBlank::try_from("feat: x").unwrap()),
            instructions: CaseInstructions::default(),
            acknowledge: Vec::new(),
            expect: Vec::new(),
        }
    }

    #[test]
    fn add_case_keeps_an_existing_file_and_its_comments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cases.yaml");
        add_case(&path, &case("one")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("# kept\n{text}")).unwrap();
        add_case(&path, &case("two")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# kept\n"), "{text}");
        let names: Vec<String> = read(&path)
            .unwrap()
            .cases
            .into_iter()
            .map(|c| c.name.to_string())
            .collect();
        assert_eq!(names, ["one", "two"]);
        let err = add_case(&path, &case("two")).unwrap_err().to_string();
        assert!(err.contains("already used"), "{err}");
    }

    #[test]
    fn every_kind_of_expectation_is_written_as_a_case_file_writes_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cases.yaml");
        let mut written = case("one");
        for ask in [
            Ask::Result(Verdict::Fail),
            Ask::Relevant(false),
            Ask::Rationale(ExpectationText::try_from("names the query").unwrap()),
            Ask::At(At {
                file: RepoFile::try_from("src/a.rs").unwrap(),
                range: crate::at::Range::try_from("48:14-27").unwrap(),
                side: crate::documents::Side::Before,
            }),
        ] {
            written.expect.push(Expectation {
                rule: RuleName::try_from("r").unwrap(),
                ask,
            });
        }
        add_case(&path, &written).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for line in [
            "result: fail",
            "relevant: false",
            "rationale: names the query",
            "file: src/a.rs",
            "range: 48:14-27",
            "side: before",
        ] {
            assert!(text.contains(line), "{line}: {text}");
        }
        assert_eq!(read(&path).unwrap().cases, vec![written]);
    }

    #[test]
    fn add_case_rewrites_a_file_whose_list_is_not_last() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cases.yaml");
        std::fs::write(&path, "cases: []\nschema_version: 1\n").unwrap();
        add_case(&path, &case("one")).unwrap();
        assert_eq!(read(&path).unwrap().cases, vec![case("one")]);
    }

    #[test]
    fn a_malformed_case_is_refused_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cases.yaml");
        let bad = [
            ("commit: abc", "not a full commit id"),
            ("expect: [{rule: r}]", "exactly one of"),
            (
                "expect: [{rule: r, result: pass, relevant: true}]",
                "exactly one of",
            ),
            ("expect: [{rule: r, rationale: ' '}]", "empty"),
            ("expect: [{rule: r, result: maybe}]", "maybe"),
            (
                "expect: [{rule: no-raw-sql, result: pass}]",
                "not a rule name",
            ),
            ("expect: [{rule: r, result: null}]", "null"),
            ("expect: [{rule: r, relevant: null}]", "null"),
            ("expect: [{rule: r, rationale: null}]", "null"),
            ("expect: [{rule: r, rationale: ''}]", "empty"),
            ("expect: [{rule: r, verdict: pass}]", "verdict"),
            ("expect: [{result: pass}]", "rule"),
            (
                "expect: [{rule: r, at: {file: a, range: 5-4}}]",
                "ends before it starts",
            ),
            (
                "expect: [{rule: r, at: {file: a, range: 0}}]",
                "not a range",
            ),
            ("expect: [{rule: r, at: {file: a}}]", "range"),
            (
                "expect: [{rule: r, at: {file: ../a, range: 1}}]",
                "names no file",
            ),
            (
                "expect: [{rule: r, at: {file: a, range: 1, line: 2}}]",
                "line",
            ),
            (
                "expect: [{rule: r, at: {file: a, range: 1}, result: fail}]",
                "exactly one of",
            ),
            ("pull_request: 0", "nonzero"),
            ("pull_request: -1", "-1"),
            ("pull_request: twelve", "twelve"),
        ];
        for (line, says) in bad {
            let mut fields = format!("    commit: {}\n    base: null\n", "a".repeat(40));
            if line.starts_with("commit") {
                fields = format!("    {line}\n    base: null\n");
            } else {
                fields.push_str(&format!("    {line}\n"));
            }
            std::fs::write(
                &path,
                format!("schema_version: 1\ncases:\n  - name: c\n{fields}"),
            )
            .unwrap();
            let err = read(&path).unwrap_err().to_string();
            assert!(err.contains(says), "{line}: {err}");
        }
        std::fs::write(&path, "schema_version: 2\ncases: []\n").unwrap();
        assert!(read(&path)
            .unwrap_err()
            .to_string()
            .contains("only 1 exists"));
    }
}
