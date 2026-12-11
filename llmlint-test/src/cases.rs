//! Case files: the commits a suite registers and what each rule should say
//! about them. A persistence format, versioned by `schema_version: 1`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::names::{
    CaseName, CommitId, ExpectationText, NonBlank, RepoDir, RepoFile, RuleName, WarningKey,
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
    #[schemars(range(min = 1, max = 1))]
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
    /// The commit's only parent, as registered; `null` only for a root commit.
    /// A case whose commit's parents are not exactly this is refused.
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

/// A case's additions to the instruction settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CaseInstructions {
    /// Current file -> historical directory, over the settings' map.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub map: BTreeMap<RepoFile, RepoDir>,
    /// Globs of current files never carried, beside the settings' globs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore: Vec<String>,
}

impl CaseInstructions {
    fn is_empty(&self) -> bool {
        self.map.is_empty() && self.ignore.is_empty()
    }
}

/// One expectation about one rule: what it asks of the rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawExpectation", into = "RawExpectation")]
pub struct Expectation {
    /// The rule, as today's configs name it.
    pub rule: RuleName,
    /// What it asks.
    pub ask: Ask,
}

/// An expectation as a case file writes it: exactly one of `result`,
/// `relevant` and `rationale` is given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("oneOf" = [
    {"required": ["result"]},
    {"required": ["relevant"]},
    {"required": ["rationale"]}
]))]
#[schemars(rename = "Expectation")]
struct RawExpectation {
    /// The rule, as today's configs name it.
    rule: RuleName,
    /// The rule was judged and passed or failed. A rule that was not judged
    /// fails this expectation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<Verdict>,
    /// Whether the rule was judged (passed or failed) at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    relevant: Option<bool>,
    /// What the rule's rationale should say, decided by a judge. Needs
    /// rationales on for the rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rationale: Option<String>,
}

impl JsonSchema for Expectation {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        RawExpectation::schema_name()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        RawExpectation::json_schema(generator)
    }
}

impl TryFrom<RawExpectation> for Expectation {
    type Error = String;

    fn try_from(raw: RawExpectation) -> std::result::Result<Self, String> {
        let ask = match (raw.result, raw.relevant, raw.rationale) {
            (Some(result), None, None) => Ask::Result(result),
            (None, Some(relevant), None) => Ask::Relevant(relevant),
            (None, None, Some(text)) => Ask::Rationale(ExpectationText::try_from(text)?),
            _ => {
                return Err(format!(
                    "an expectation about rule {:?} gives exactly one of `result`, `relevant` \
                     and `rationale`",
                    raw.rule
                ))
            }
        };
        Ok(Expectation {
            rule: raw.rule,
            ask,
        })
    }
}

impl From<Expectation> for RawExpectation {
    fn from(expectation: Expectation) -> Self {
        let mut raw = RawExpectation {
            rule: expectation.rule,
            result: None,
            relevant: None,
            rationale: None,
        };
        match expectation.ask {
            Ask::Result(verdict) => raw.result = Some(verdict),
            Ask::Relevant(relevant) => raw.relevant = Some(relevant),
            Ask::Rationale(text) => raw.rationale = Some(text.into()),
        }
        raw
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
    /// The word a report uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Fail => "fail",
        }
    }
}

/// What an expectation asks; a report writes it as the case file does
/// (`{"result": "fail"}`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
    /// `result:`.
    Result(Verdict),
    /// `relevant:`.
    Relevant(bool),
    /// `rationale:`.
    Rationale(ExpectationText),
}

impl std::fmt::Display for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ask::Result(verdict) => write!(f, "result: {}", verdict.as_str()),
            Ask::Relevant(relevant) => write!(f, "relevant: {relevant}"),
            Ask::Rationale(text) => write!(f, "rationale: {text}"),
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
    for case in &file.cases {
        check_case(path, case)?;
    }
    Ok(file)
}

fn check_case(path: &Path, case: &Case) -> Result<()> {
    for glob in &case.instructions.ignore {
        globset::Glob::new(glob).map_err(|e| Error::Case {
            path: path.to_path_buf(),
            case: case.name.to_string(),
            reason: format!("{glob:?}: {e}"),
        })?;
    }
    Ok(())
}

/// Every case file the `globs` select under `root`, sorted, each read and
/// checked, with every case name unique across them.
pub fn discover(root: &Path, globs: &[String]) -> Result<Vec<Loaded>> {
    let mut builder = globset::GlobSetBuilder::new();
    for glob in globs {
        builder.add(globset::Glob::new(glob).map_err(|e| Error::Setting {
            setting: "cases".to_string(),
            reason: format!("{glob:?}: {e}"),
        })?);
    }
    let set = builder.build().map_err(|e| Error::Setting {
        setting: "cases".to_string(),
        reason: e.to_string(),
    })?;
    let mut files = BTreeSet::new();
    for entry in ignore::WalkBuilder::new(root)
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build()
    {
        // An unreadable directory would silently shrink the suite.
        let entry = entry.map_err(|e| Error::File {
            path: root.to_path_buf(),
            reason: format!("cannot list the case files: {e}"),
        })?;
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(root) else {
            continue;
        };
        if set.is_match(relative) {
            files.insert(entry.path().to_path_buf());
        }
    }
    let mut loaded = Vec::new();
    let mut seen: BTreeMap<CaseName, PathBuf> = BTreeMap::new();
    for file in files {
        for case in read(&file)?.cases {
            if let Some(first) = seen.insert(case.name.clone(), file.clone()) {
                return Err(Error::Case {
                    path: file,
                    case: case.name.to_string(),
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
pub fn append(path: &Path, case: &Case) -> Result<()> {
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
            std::fs::create_dir_all(parent).map_err(|e| Error::io("create", parent, e))?;
        }
        return std::fs::write(path, rendered).map_err(|e| Error::io("write", path, e));
    }
    let mut existing = read(path)?;
    if existing.cases.iter().any(|c| c.name == case.name) {
        return Err(Error::Case {
            path: path.to_path_buf(),
            case: case.name.to_string(),
            reason: "the name is already used in this file; pass another --name".to_string(),
        });
    }
    let text = std::fs::read_to_string(path).map_err(|e| Error::io("read", path, e))?;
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
    std::fs::write(path, text).map_err(|e| Error::io("write", path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(name: &str) -> Case {
        Case {
            name: CaseName::try_from(name).unwrap(),
            commit: CommitId::try_from("a".repeat(40)).unwrap(),
            base: Some(CommitId::try_from("b".repeat(40)).unwrap()),
            subject: Some(NonBlank::try_from("feat: x").unwrap()),
            instructions: CaseInstructions::default(),
            acknowledge: Vec::new(),
            expect: Vec::new(),
        }
    }

    #[test]
    fn append_keeps_an_existing_file_and_its_comments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cases.yaml");
        append(&path, &case("one")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("# kept\n{text}")).unwrap();
        append(&path, &case("two")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# kept\n"), "{text}");
        let names: Vec<String> = read(&path)
            .unwrap()
            .cases
            .into_iter()
            .map(|c| c.name.to_string())
            .collect();
        assert_eq!(names, ["one", "two"]);
        let err = append(&path, &case("two")).unwrap_err().to_string();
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
        ] {
            written.expect.push(Expectation {
                rule: RuleName::try_from("r").unwrap(),
                ask,
            });
        }
        append(&path, &written).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for line in [
            "result: fail",
            "relevant: false",
            "rationale: names the query",
        ] {
            assert!(text.contains(line), "{line}: {text}");
        }
        assert_eq!(read(&path).unwrap().cases, vec![written]);
    }

    #[test]
    fn append_rewrites_a_file_whose_list_is_not_last() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cases.yaml");
        std::fs::write(&path, "cases: []\nschema_version: 1\n").unwrap();
        append(&path, &case("one")).unwrap();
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
