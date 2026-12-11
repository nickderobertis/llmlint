//! The validated names the files a user writes carry: a case's name, a full
//! commit id, and the repository-relative paths `instructions.map` maps. Each
//! is checked once, where it is read (a case file, a settings layer, an SDK
//! value), so nothing downstream sees one that would leave the repository or
//! name nothing.

use std::borrow::Cow;
use std::fmt;
use std::ops::Deref;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize};

macro_rules! validated {
    ($(#[$doc:meta])* $name:ident, $check:expr, $schema:tt) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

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
                let check: fn(String) -> Result<String, String> = $check;
                check(value).map($name)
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
                json_schema!($schema)
            }
        }
    };
}

validated!(
    /// A case's name: unique across a suite, never blank.
    CaseName,
    |name| {
        if name.trim().is_empty() {
            Err("a case needs a name".to_string())
        } else {
            Ok(name)
        }
    },
    {"type": "string", "minLength": 1, "pattern": "\\S"}
);

validated!(
    /// What a `rationale` expectation asks the rule's rationale to say: never
    /// blank, since a judge cannot decide an empty expectation.
    ExpectationText,
    |text| {
        if text.trim().is_empty() {
            Err("its `rationale` is empty".to_string())
        } else {
            Ok(text)
        }
    },
    {"type": "string", "minLength": 1, "pattern": "\\S"}
);

validated!(
    /// A rule's name, as llmlint's config schema constrains it: an ASCII
    /// letter, then letters, digits or underscores. Whether a config declares
    /// it is a separate lookup against today's configs.
    RuleName,
    |name| {
        let mut bytes = name.bytes();
        let first_ok = bytes.next().is_some_and(|b| b.is_ascii_alphabetic());
        if first_ok && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            Ok(name)
        } else {
            Err(format!(
                "{name:?} is not a rule name: an ASCII letter, then letters, digits or \
                 underscores"
            ))
        }
    },
    {"type": "string", "pattern": "^[A-Za-z][A-Za-z0-9_]*$"}
);

validated!(
    /// Text that says something: never empty or only whitespace.
    NonBlank,
    |text| {
        if text.trim().is_empty() {
            Err("it is blank".to_string())
        } else {
            Ok(text)
        }
    },
    {"type": "string", "minLength": 1, "pattern": "\\S"}
);

validated!(
    /// A file's own name, found in a directory (`AGENTS.md`): never blank, `.`,
    /// `..`, or holding a path separator.
    FileName,
    |name| {
        if name.trim().is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
            Err(format!(
                "{name:?} is not a file name; each entry names a file found in a directory, \
                 such as `AGENTS.md`"
            ))
        } else {
            Ok(name)
        }
    },
    {"type": "string", "minLength": 1, "pattern": "^(?!\\.{1,2}$)[^/\\\\]*\\S[^/\\\\]*$"}
);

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

    /// The key's first part.
    pub fn as_str(self) -> &'static str {
        match self {
            WarningKind::InstructionNotPlaced => "instruction-not-placed",
            WarningKind::CarriedNotPlaced => "carried-not-placed",
            WarningKind::ConfigChanged => "config-changed",
            WarningKind::UnknownRuleIgnore => "unknown-rule-ignore",
        }
    }

    /// The warning key of this kind about `subject` (`config-changed:a.yml`).
    pub fn key(self, subject: &str) -> WarningKey {
        WarningKey::try_from(format!("{}:{subject}", self.as_str()))
            .expect("a warning kind and a subject form a key")
    }
}

validated!(
    /// A warning's stable key, as `acknowledge` names it: a warning kind, `:`,
    /// and what it is about (`instruction-not-placed:docs/AGENTS.md`).
    WarningKey,
    |key| {
        let known = key.split_once(':').is_some_and(|(kind, subject)| {
            !subject.trim().is_empty() && WarningKind::ALL.iter().any(|k| k.as_str() == kind)
        });
        if known {
            Ok(key)
        } else {
            Err(format!(
                "{key:?} is not a warning key: one of {} then `:` and what it is about",
                WarningKind::ALL
                    .iter()
                    .map(|k| format!("`{}`", k.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
    },
    {"type": "string", "pattern": "^(instruction-not-placed|carried-not-placed|config-changed|unknown-rule-ignore):.*\\S"}
);

validated!(
    /// A commit's full id: 40 (SHA-1) or 64 (SHA-256) hexadecimal digits.
    CommitId,
    |id| {
        if (id.len() == 40 || id.len() == 64) && id.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(id)
        } else {
            Err(format!("{id:?} is not a full commit id"))
        }
    },
    {"type": "string", "pattern": "^([0-9a-fA-F]{40}|[0-9a-fA-F]{64})$"}
);

validated!(
    /// A file in the repository, relative to its root and `/`-separated: never
    /// empty, absolute, or leaving the root through `..`.
    RepoFile,
    |path| {
        let normal = relative(path.clone())?;
        if normal.is_empty() {
            Err(format!("{path:?} names no file in the repository"))
        } else {
            Ok(normal)
        }
    },
    {"type": "string", "minLength": 1}
);

validated!(
    /// A directory in the repository, relative to its root: `""` or `.` for
    /// the root, never absolute or leaving the root through `..`. Held
    /// normalized: no `./`, no trailing `/`.
    RepoDir,
    relative,
    {"type": "string"}
);

/// `path` normalized as a repository-relative path, or why it is not one.
fn relative(path: String) -> Result<String, String> {
    let refuse = |why: &str| {
        Err(format!(
            "{path:?} {why}; it must be relative to the repository"
        ))
    };
    // Checked as it will be used: trimmed, so padding cannot hide an absolute path.
    let trimmed = path.trim();
    if trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed.as_bytes().get(1) == Some(&b':')
    {
        return refuse("is absolute or not `/`-separated");
    }
    let mut parts = Vec::new();
    for part in trimmed.split('/') {
        match part {
            "" | "." => {}
            ".." => return refuse("leaves the repository through `..`"),
            other => parts.push(other),
        }
    }
    Ok(parts.join("/"))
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
            ("", ""),
            ("a//b/./c/", "a/b/c"),
        ] {
            assert_eq!(&*RepoDir::try_from(written).unwrap(), dir, "{written}");
        }
        for bad in [
            "/etc",
            "../up",
            "a/../../b",
            "C:/x",
            "a\\b",
            " C:/x",
            " /etc",
        ] {
            assert!(RepoDir::try_from(bad).is_err(), "{bad}");
        }
        assert_eq!(
            &*RepoFile::try_from("./svc/AGENTS.md").unwrap(),
            "svc/AGENTS.md"
        );
        assert!(RepoFile::try_from(".").is_err());
    }

    #[test]
    fn a_file_name_and_a_warning_key_are_checked() {
        assert!(FileName::try_from("AGENTS.md").is_ok());
        for bad in ["", " ", ".", "..", "a/b", "a\\b"] {
            assert!(FileName::try_from(bad).is_err(), "{bad:?}");
        }
        for kind in WarningKind::ALL {
            assert_eq!(&*kind.key("x"), format!("{}:x", kind.as_str()));
        }
        for bad in ["config-changed", "config-changed: ", "made-up:x", "x"] {
            assert!(WarningKey::try_from(bad).is_err(), "{bad:?}");
        }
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

    #[test]
    fn a_name_is_never_blank_and_a_commit_id_is_full() {
        assert!(CaseName::try_from(" ").is_err());
        assert!(ExpectationText::try_from(" \n").is_err());
        assert_eq!(&*ExpectationText::try_from("says why").unwrap(), "says why");
        assert_eq!(&*CaseName::try_from("ok").unwrap(), "ok");
        assert!(CommitId::try_from("abc").is_err());
        assert!(CommitId::try_from("g".repeat(40)).is_err());
        assert!(CommitId::try_from("a".repeat(40)).is_ok());
        assert!(CommitId::try_from("B".repeat(64)).is_ok());
    }
}
