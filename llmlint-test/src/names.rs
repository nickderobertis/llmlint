//! The validated names the files a user writes carry: a case's name, a full
//! commit id, and the repository-relative paths `instructions.map` maps. Each
//! is checked once, where it is read (a case file, a settings layer, an SDK
//! value), so nothing downstream sees one that would leave the repository or
//! name nothing.

use std::borrow::Cow;
use std::fmt;
use std::num::NonZeroU64;
use std::ops::Deref;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize};

/// The grammars, as regular expressions. Each type's runtime check is its
/// pattern and nothing else (then a path is normalized), and its JSON Schema
/// emits the same pattern, so the schema and the check have one source.
/// Written in the subset `regex` and ECMA-262 (JSON Schema's dialect) read
/// alike: no lookaround, no backreferences.
mod grammar {
    /// Text holding something other than whitespace.
    pub const NON_BLANK: &str = r"\S";
    /// llmlint's rule-name grammar (`assets/llmlint.schema.json`, held to it
    /// by a test): an ASCII letter, then letters, digits or underscores.
    pub const RULE: &str = r"[A-Za-z][A-Za-z0-9_]*";
    /// A file's own name: no separator, and something besides dots and
    /// whitespace, so never blank, `.` or `..`.
    pub const FILE_NAME: &str = r"[^/\\]*[^/\\.\s][^/\\]*";
    /// A full commit id: SHA-1 or SHA-256.
    pub const COMMIT: &str = r"[0-9a-fA-F]{40}|[0-9a-fA-F]{64}";

    /// A path outside the repository, as a canonical absolute path is written
    /// on any platform: `/…`, a drive (`C:/…`, `C:\…`) or a UNC share.
    pub const OUTSIDE: &str = r"(?:/|[A-Za-z]:[/\\]|\\\\)[^\n]*";

    /// Any later segment of a repository path except `..`: empty, `.`, or a
    /// name (a leading `..` needs more after it).
    const SEGMENT: &str = r"(?:[^/\\.][^/\\]*|\.(?:[^/\\.][^/\\]*|\.[^/\\]+)?)?";
    /// The first segment naming something: not `.` or `..`, and not a drive
    /// (`C:`), so the path is never absolute on any platform.
    const FIRST: &str = r"(?:[^/\\.]|[^/\\.][^/\\:][^/\\]*|\.[^/\\.:][^/\\]*|\.\.[^/\\]+)";
    /// Leading `./` steps (`.`, `./`, `.//.`), which normalize to nothing.
    const HERE: &str = r"\.(?:/\.?)*";

    /// A repository file: optional `./` steps, then a path naming something.
    pub fn repo_file() -> String {
        format!("(?:{HERE}/)?{FIRST}(?:/{SEGMENT})*")
    }

    /// A repository directory: a file's grammar, or the root (``, `.`, `./`).
    pub fn repo_dir() -> String {
        format!("(?:{}|{HERE})?", repo_file())
    }

    /// `pattern` matching a whole string.
    pub fn whole(pattern: &str) -> String {
        format!("^(?:{pattern})$")
    }
}

macro_rules! validated {
    (
        $(#[$doc:meta])* $name:ident,
        pattern: $pattern:expr,
        normalize: $normalize:expr,
        refuse: $refuse:expr
    ) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// The pattern a value matches: its check, and its JSON Schema.
            pub fn pattern() -> String {
                $pattern
            }

            fn regex() -> &'static regex::Regex {
                static REGEX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
                    regex::Regex::new(&$name::pattern()).expect("the grammar compiles")
                });
                &REGEX
            }
        }

        // Debug as the text it holds, so a message quoting one with `{:?}`
        // reads as the string the user wrote.
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Debug::fmt(&self.0, f)
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;

            fn try_from(value: String) -> Result<Self, String> {
                if $name::regex().is_match(&value) {
                    let normalize: fn(String) -> String = $normalize;
                    Ok($name(normalize(value)))
                } else {
                    let refuse: fn(&str) -> String = $refuse;
                    Err(refuse(&value))
                }
            }
        }

        impl TryFrom<&str> for $name {
            type Error = String;

            fn try_from(value: &str) -> Result<Self, String> {
                $name::try_from(value.to_string())
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> String {
                value.0
            }
        }

        impl Deref for $name {
            type Target = str;

            fn deref(&self) -> &str {
                &self.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl std::borrow::Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl JsonSchema for $name {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({"type": "string", "pattern": $name::pattern()})
            }
        }
    };
}

fn as_written(value: String) -> String {
    value
}

validated!(
    /// A case's name: unique across a suite, never blank.
    CaseName,
    pattern: grammar::NON_BLANK.to_string(),
    normalize: as_written,
    refuse: |_| "a case needs a name".to_string()
);

validated!(
    /// What a `rationale` expectation asks the rule's rationale to say: never
    /// blank, since a judge cannot decide an empty expectation.
    ExpectationText,
    pattern: grammar::NON_BLANK.to_string(),
    normalize: as_written,
    refuse: |_| "its `rationale` is empty".to_string()
);

validated!(
    /// A rule's name, as llmlint's config schema constrains it: an ASCII
    /// letter, then letters, digits or underscores. Whether a config declares
    /// it is a separate lookup against today's configs.
    RuleName,
    pattern: grammar::whole(grammar::RULE),
    normalize: as_written,
    refuse: |name| format!(
        "{name:?} is not a rule name: an ASCII letter, then letters, digits or underscores"
    )
);

validated!(
    /// Text that says something: never empty or only whitespace.
    NonBlank,
    pattern: grammar::NON_BLANK.to_string(),
    normalize: as_written,
    refuse: |_| "it is blank".to_string()
);

validated!(
    /// A file's own name, found in a directory (`AGENTS.md`): no path
    /// separator, and more than dots and whitespace.
    FileName,
    pattern: grammar::whole(grammar::FILE_NAME),
    normalize: as_written,
    refuse: |name| format!(
        "{name:?} is not a file name; each entry names a file found in a directory, such as \
         `AGENTS.md`"
    )
);

validated!(
    /// A commit's full id: 40 (SHA-1) or 64 (SHA-256) hexadecimal digits,
    /// held lower-case as git writes it, so an id written in upper case
    /// compares equal to git's.
    CommitId,
    pattern: grammar::whole(grammar::COMMIT),
    normalize: |id| id.to_ascii_lowercase(),
    refuse: |id| format!("{id:?} is not a full commit id")
);

validated!(
    /// A file in the repository, relative to its root and `/`-separated: never
    /// empty, absolute, a drive, or leaving the root through `..`. Held
    /// normalized: no `./`, no empty segment, no trailing `/`.
    RepoFile,
    pattern: grammar::whole(&grammar::repo_file()),
    normalize: normalized,
    refuse: |path| format!(
        "{path:?} names no file relative to the repository: it must be `/`-separated, never \
         absolute, a drive or `..`"
    )
);

validated!(
    /// A directory in the repository, relative to its root: `""`, `.` or `./`
    /// for the root, never absolute, a drive, or leaving the root through
    /// `..`. Held normalized: no `./`, no trailing `/`.
    RepoDir,
    pattern: grammar::whole(&grammar::repo_dir()),
    normalize: normalized,
    refuse: |path| format!(
        "{path:?} names no directory relative to the repository: it must be `/`-separated, \
         never absolute, a drive or `..`"
    )
);

validated!(
    /// A file outside the repository, by its absolute path: a file today's
    /// resolution reads that no snapshot can hold.
    OutsideFile,
    pattern: grammar::whole(grammar::OUTSIDE),
    normalize: as_written,
    refuse: |path| format!("{path:?} is not an absolute path")
);

/// A pull request's number on the host of the repository's `origin`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
#[schemars(inline)]
pub struct PullRequest(NonZeroU64);

impl PullRequest {
    /// The number.
    pub fn number(self) -> NonZeroU64 {
        self.0
    }
}

impl From<NonZeroU64> for PullRequest {
    fn from(number: NonZeroU64) -> Self {
        PullRequest(number)
    }
}

impl std::str::FromStr for PullRequest {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        text.parse()
            .map(PullRequest)
            .map_err(|_| format!("{text:?} is not a pull request number (1, 2, ...)"))
    }
}

/// `pull request #12`, as every message names one.
impl fmt::Display for PullRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "pull request #{}", self.0)
    }
}

/// A file today's llmlint resolution reads: in the repository, or outside it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CarriedFile {
    /// Relative to the repository's root.
    Repo(RepoFile),
    /// Outside the repository, by its absolute path.
    Outside(OutsideFile),
}

impl CarriedFile {
    fn pattern() -> String {
        format!("{}|{}", grammar::repo_file(), grammar::OUTSIDE)
    }
}

impl TryFrom<&str> for CarriedFile {
    type Error = String;

    fn try_from(path: &str) -> Result<Self, String> {
        RepoFile::try_from(path)
            .map(CarriedFile::Repo)
            .or_else(|_| OutsideFile::try_from(path).map(CarriedFile::Outside))
            .map_err(|_| {
                format!("{path:?} is neither a file in the repository nor an absolute path")
            })
    }
}

impl fmt::Display for CarriedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CarriedFile::Repo(path) => path.fmt(f),
            CarriedFile::Outside(path) => path.fmt(f),
        }
    }
}

validated!(
    /// What `llmlint --version` prints: `llmlint` and a release version
    /// (`llmlint 0.4.14`), a pre-release or build suffix allowed.
    LlmlintVersion,
    pattern: grammar::whole(r"llmlint [0-9]+\.[0-9]+\.[0-9]+[0-9A-Za-z.+-]*"),
    normalize: as_written,
    refuse: |text| format!("{text:?} is not `llmlint <version>`")
);

validated!(
    /// The id of one rationale expectation in a judge call: `e` and its place
    /// among the case's expectations, counted from 1 (`e1`, `e2`).
    ExpectationId,
    pattern: grammar::whole("e[1-9][0-9]*"),
    normalize: as_written,
    refuse: |text| format!("{text:?} is not an expectation id (`e1`, `e2`, ...)")
);

impl ExpectationId {
    /// The id of the expectation at `index` among a case's, counted from 0.
    pub fn at(index: usize) -> ExpectationId {
        ExpectationId::try_from(format!("e{}", index + 1)).expect("e and a count is an id")
    }
}

/// A path the grammar accepted, without `.` steps and empty segments.
fn normalized(path: String) -> String {
    path.split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// A glob over `/`-separated paths, compiled when read: one that does not
/// compile is refused where it is written. Its grammar is globset's, which a
/// JSON Schema pattern cannot state, so the schema says it in words.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Glob(String);

impl Glob {
    /// The compiled glob.
    pub fn compiled(&self) -> globset::Glob {
        globset::Glob::new(&self.0).expect("a Glob compiled when it was read")
    }
}

/// The set matching any of `globs`. Each glob parsed when it was read, but
/// its matcher is only built here, and a set can still fail to build (one
/// glob, or several together, past the matcher's size limit): that failure is
/// returned, for the caller to name the setting it came from.
pub fn glob_set<'a>(globs: impl IntoIterator<Item = &'a Glob>) -> Result<globset::GlobSet, String> {
    let mut builder = globset::GlobSetBuilder::new();
    let mut count = 0usize;
    for glob in globs {
        builder.add(glob.compiled());
        count += 1;
    }
    builder
        .build()
        .map_err(|e| format!("its {count} globs cannot be matched together: {e}"))
}

impl fmt::Debug for Glob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for Glob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A glob as an error message quotes it: a long one by its start and length.
fn shown(glob: &str) -> String {
    const SHOWN: usize = 60;
    match glob.char_indices().nth(SHOWN) {
        None => format!("{glob:?}"),
        Some((end, _)) => format!("{:?}… ({} characters)", &glob[..end], glob.chars().count()),
    }
}

impl TryFrom<String> for Glob {
    type Error = String;

    fn try_from(glob: String) -> Result<Self, String> {
        match globset::Glob::new(&glob) {
            // Parsing builds no matcher: build this glob's alone, so one past
            // the matcher's size limit is refused where it is written.
            Ok(parsed) => match globset::GlobSetBuilder::new().add(parsed).build() {
                Ok(_) => Ok(Glob(glob)),
                Err(e) => Err(format!("{} cannot be matched: {e}", shown(&glob))),
            },
            Err(e) => Err(format!("{glob:?} is not a glob: {e}")),
        }
    }
}

impl TryFrom<&str> for Glob {
    type Error = String;

    fn try_from(glob: &str) -> Result<Self, String> {
        Glob::try_from(glob.to_string())
    }
}

impl From<Glob> for String {
    fn from(glob: Glob) -> String {
        glob.0
    }
}

impl JsonSchema for Glob {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Glob".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "A glob over `/`-separated paths (`*`, `**`, `?`, `[...]`, `{a,b}`), \
                            refused when it does not compile."
        })
    }
}

/// The kinds of warning a case reports, each the first part of its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarningKind {
    /// An instruction file whose place is not exactly one location.
    InstructionNotPlaced,
    /// Another carried file whose place is not exactly one location.
    CarriedNotPlaced,
    /// A carried config or rules file the commit changes.
    ConfigChanged,
    /// An inline ignore directive naming a rule no loaded config declares.
    UnknownRuleIgnore,
}

impl WarningKind {
    /// Every kind.
    pub const ALL: [WarningKind; 4] = [
        WarningKind::InstructionNotPlaced,
        WarningKind::CarriedNotPlaced,
        WarningKind::ConfigChanged,
        WarningKind::UnknownRuleIgnore,
    ];

    /// The kinds whose subject is one repository file.
    const ABOUT_A_REPO_FILE: [WarningKind; 2] = [
        WarningKind::InstructionNotPlaced,
        WarningKind::ConfigChanged,
    ];

    /// The key's first part.
    pub fn as_str(self) -> &'static str {
        match self {
            WarningKind::InstructionNotPlaced => "instruction-not-placed",
            WarningKind::CarriedNotPlaced => "carried-not-placed",
            WarningKind::ConfigChanged => "config-changed",
            WarningKind::UnknownRuleIgnore => "unknown-rule-ignore",
        }
    }
}

/// A warning's stable key, as `acknowledge` names it and a report writes it:
/// its kind, `:`, and what it is about (`instruction-not-placed:docs/AGENTS.md`,
/// `unknown-rule-ignore:src/a.rs:no_raw_sql`). Only these shapes exist, each
/// over a validated repository file and rule name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum WarningKey {
    /// `instruction-not-placed:<path>`.
    InstructionNotPlaced(RepoFile),
    /// `carried-not-placed:<path>`: in the repository, or an absolute path
    /// outside it.
    CarriedNotPlaced(CarriedFile),
    /// `config-changed:<path>`.
    ConfigChanged(RepoFile),
    /// `unknown-rule-ignore:<path>:<rule>`.
    UnknownRuleIgnore {
        /// The file holding the directive.
        path: RepoFile,
        /// The undeclared rule it names.
        rule: RuleName,
    },
}

impl WarningKey {
    /// The warning's kind.
    pub fn kind(&self) -> WarningKind {
        match self {
            WarningKey::InstructionNotPlaced(_) => WarningKind::InstructionNotPlaced,
            WarningKey::CarriedNotPlaced(_) => WarningKind::CarriedNotPlaced,
            WarningKey::ConfigChanged(_) => WarningKind::ConfigChanged,
            WarningKey::UnknownRuleIgnore { .. } => WarningKind::UnknownRuleIgnore,
        }
    }

    /// The pattern a written key matches: its check, and its JSON Schema.
    /// Groups: 1 a repository-file kind, 2 its file; 3 a carried file; 4
    /// the ignore's file, 5 its rule.
    pub fn pattern() -> String {
        let file_kinds = WarningKind::ABOUT_A_REPO_FILE
            .map(WarningKind::as_str)
            .join("|");
        let file = grammar::repo_file();
        grammar::whole(&format!(
            "({file_kinds}):({file})|{}:({})|{}:({file}):({})",
            WarningKind::CarriedNotPlaced.as_str(),
            CarriedFile::pattern(),
            WarningKind::UnknownRuleIgnore.as_str(),
            grammar::RULE
        ))
    }

    fn regex() -> &'static regex::Regex {
        static REGEX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(&WarningKey::pattern()).expect("the grammar compiles")
        });
        &REGEX
    }
}

impl fmt::Display for WarningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = self.kind().as_str();
        match self {
            WarningKey::InstructionNotPlaced(path) | WarningKey::ConfigChanged(path) => {
                write!(f, "{kind}:{path}")
            }
            WarningKey::CarriedNotPlaced(file) => write!(f, "{kind}:{file}"),
            WarningKey::UnknownRuleIgnore { path, rule } => write!(f, "{kind}:{path}:{rule}"),
        }
    }
}

impl TryFrom<String> for WarningKey {
    type Error = String;

    fn try_from(key: String) -> Result<Self, String> {
        let refuse = || {
            let shapes: Vec<String> = WarningKind::ALL
                .iter()
                .map(|kind| match kind {
                    WarningKind::UnknownRuleIgnore => format!("`{}:<file>:<rule>`", kind.as_str()),
                    _ => format!("`{}:<file>`", kind.as_str()),
                })
                .collect();
            format!(
                "{key:?} is not a warning key: one of {}, each file relative to the repository \
                 (a carried one may be absolute, outside it)",
                shapes.join(", ")
            )
        };
        let parts = WarningKey::regex().captures(&key).ok_or_else(refuse)?;
        let text = |group: usize| parts.get(group).map(|m| m.as_str());
        let file = |group: usize| RepoFile::try_from(text(group).unwrap_or_default());
        if let Some(kind) = text(1) {
            let path = file(2)?;
            return Ok(if kind == WarningKind::ConfigChanged.as_str() {
                WarningKey::ConfigChanged(path)
            } else {
                WarningKey::InstructionNotPlaced(path)
            });
        }
        if let Some(carried) = text(3) {
            return Ok(WarningKey::CarriedNotPlaced(CarriedFile::try_from(
                carried,
            )?));
        }
        Ok(WarningKey::UnknownRuleIgnore {
            path: file(4)?,
            rule: RuleName::try_from(text(5).unwrap_or_default())?,
        })
    }
}

impl TryFrom<&str> for WarningKey {
    type Error = String;

    fn try_from(key: &str) -> Result<Self, String> {
        WarningKey::try_from(key.to_string())
    }
}

impl From<WarningKey> for String {
    fn from(key: WarningKey) -> String {
        key.to_string()
    }
}

impl JsonSchema for WarningKey {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "WarningKey".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "pattern": WarningKey::pattern()})
    }
}

/// A notice's stable key. A notice never fails a case, so nothing
/// acknowledges one; only this shape exists.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum NoticeKey {
    /// `instruction-changed:<path>`: the commit changes an instruction file,
    /// which keeps the commit's version.
    InstructionChanged(RepoFile),
}

impl NoticeKey {
    const INSTRUCTION_CHANGED: &str = "instruction-changed";

    /// The pattern a written key matches.
    pub fn pattern() -> String {
        grammar::whole(&format!(
            "{}:({})",
            NoticeKey::INSTRUCTION_CHANGED,
            grammar::repo_file()
        ))
    }
}

impl fmt::Display for NoticeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoticeKey::InstructionChanged(path) => {
                write!(f, "{}:{path}", NoticeKey::INSTRUCTION_CHANGED)
            }
        }
    }
}

impl TryFrom<String> for NoticeKey {
    type Error = String;

    fn try_from(key: String) -> Result<Self, String> {
        static REGEX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(&NoticeKey::pattern()).expect("the grammar compiles")
        });
        let path = REGEX
            .captures(&key)
            .and_then(|parts| parts.get(1))
            .ok_or_else(|| format!("{key:?} is not a notice key"))?;
        Ok(NoticeKey::InstructionChanged(RepoFile::try_from(
            path.as_str(),
        )?))
    }
}

impl From<NoticeKey> for String {
    fn from(key: NoticeKey) -> String {
        key.to_string()
    }
}

impl JsonSchema for NoticeKey {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "NoticeKey".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "pattern": NoticeKey::pattern()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_normalizes_and_never_leaves_the_repository() {
        for (written, dir) in [
            ("api/", "api"),
            ("./api", "api"),
            (".", ""),
            ("./", ""),
            ("", ""),
            ("a//b/./c/", "a/b/c"),
            ("..a/b..", "..a/b.."),
            (".env", ".env"),
        ] {
            assert_eq!(&*RepoDir::try_from(written).unwrap(), dir, "{written}");
        }
        for bad in [
            "/etc",
            "../up",
            "a/../../b",
            "a/..",
            "C:/x",
            "C:",
            "./C:/x",
            "a\\b",
            "..",
            "//",
        ] {
            assert!(RepoDir::try_from(bad).is_err(), "{bad}");
        }
        assert_eq!(
            &*RepoFile::try_from("./svc/AGENTS.md").unwrap(),
            "svc/AGENTS.md"
        );
        for bad in [".", "", "./", ".//.", "/a", "a/../b", "C:x"] {
            assert!(RepoFile::try_from(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_file_name_and_a_warning_key_are_checked() {
        for good in ["AGENTS.md", ".env", "a b", "...x"] {
            assert!(FileName::try_from(good).is_ok(), "{good:?}");
        }
        for bad in ["", " ", ".", "..", "...", "a/b", "a\\b"] {
            assert!(FileName::try_from(bad).is_err(), "{bad:?}");
        }
        for (written, key) in [
            (
                "config-changed:./a.yml",
                WarningKey::ConfigChanged(RepoFile::try_from("a.yml").unwrap()),
            ),
            (
                "instruction-not-placed:d/AGENTS.md",
                WarningKey::InstructionNotPlaced(RepoFile::try_from("d/AGENTS.md").unwrap()),
            ),
            (
                "carried-not-placed:r.yml",
                WarningKey::CarriedNotPlaced(CarriedFile::Repo(
                    RepoFile::try_from("r.yml").unwrap(),
                )),
            ),
            (
                "carried-not-placed:/home/u/shared.yml",
                WarningKey::CarriedNotPlaced(CarriedFile::Outside(
                    OutsideFile::try_from("/home/u/shared.yml").unwrap(),
                )),
            ),
            (
                "carried-not-placed:C:/u/shared.yml",
                WarningKey::CarriedNotPlaced(CarriedFile::Outside(
                    OutsideFile::try_from("C:/u/shared.yml").unwrap(),
                )),
            ),
            (
                "unknown-rule-ignore:a/b:c.rs:no_raw_sql",
                WarningKey::UnknownRuleIgnore {
                    path: RepoFile::try_from("a/b:c.rs").unwrap(),
                    rule: RuleName::try_from("no_raw_sql").unwrap(),
                },
            ),
        ] {
            let parsed = WarningKey::try_from(written).unwrap();
            assert_eq!(parsed, key, "{written}");
            assert_eq!(WarningKey::try_from(parsed.to_string()).unwrap(), key);
        }
        for bad in [
            "config-changed",
            "config-changed:",
            "config-changed:./",
            "config-changed:/etc/x",
            "carried-not-placed:../x",
            "config-changed:../x",
            "made-up:x",
            "x",
            "unknown-rule-ignore:a.rs",
            "unknown-rule-ignore:a.rs:1rule",
            "instruction-changed:AGENTS.md",
        ] {
            assert!(WarningKey::try_from(bad).is_err(), "{bad:?}");
        }
        let notice = NoticeKey::try_from("instruction-changed:./d/AGENTS.md".to_string()).unwrap();
        assert_eq!(notice.to_string(), "instruction-changed:d/AGENTS.md");
        assert!(NoticeKey::try_from("config-changed:a.yml".to_string()).is_err());
    }

    #[test]
    fn a_rule_name_is_llmlints_identifier() {
        for good in ["r", "no_raw_sql", "A1_b"] {
            assert!(RuleName::try_from(good).is_ok(), "{good}");
        }
        for bad in ["", "1r", "_r", "no-raw", "a b", "r\n"] {
            assert!(RuleName::try_from(bad).is_err(), "{bad:?}");
        }
        assert!(NonBlank::try_from(" \t").is_err());
    }

    /// The README lists every warning key's shape, as `acknowledge` takes it.
    #[test]
    fn the_readme_lists_every_warning_key() {
        let readme = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md"),
        )
        .expect("read the README");
        for kind in WarningKind::ALL {
            let shape = match kind {
                WarningKind::UnknownRuleIgnore => format!("- `{}:<path>:<rule>`", kind.as_str()),
                _ => format!("- `{}:<path>`", kind.as_str()),
            };
            assert!(readme.contains(&shape), "the README lacks {shape}");
        }
    }

    /// llmlint owns the rule-name grammar: its published config schema
    /// states it, and this one must be that one.
    #[test]
    fn the_rule_name_grammar_is_llmlints() {
        let schema =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/llmlint.schema.json");
        let text = std::fs::read_to_string(&schema).expect("read llmlint's config schema");
        let schema: serde_json::Value = serde_json::from_str(&text).expect("its schema is JSON");
        let pattern = schema
            .pointer("/$defs/Rule/properties/name/pattern")
            .and_then(serde_json::Value::as_str)
            .expect("llmlint's schema constrains a rule's name by a pattern");
        assert_eq!(
            pattern,
            format!("^{}$", grammar::RULE),
            "llmlint's rule-name grammar changed; update grammar::RULE to it"
        );
    }

    #[test]
    fn a_name_is_never_blank_and_a_commit_id_is_full() {
        assert!(CaseName::try_from(" ").is_err());
        assert!(ExpectationText::try_from(" \n").is_err());
        assert_eq!(&*ExpectationText::try_from("says why").unwrap(), "says why");
        assert_eq!(&*CaseName::try_from("ok").unwrap(), "ok");
        assert!(CommitId::try_from("abc").is_err());
        assert!(CommitId::try_from("g".repeat(40)).is_err());
        assert!(CommitId::try_from("a".repeat(40)).is_ok());
        assert_eq!(
            &*CommitId::try_from("B".repeat(64)).unwrap(),
            "b".repeat(64)
        );
        assert!(CommitId::try_from(format!("{}\n", "a".repeat(40))).is_err());
    }
}
