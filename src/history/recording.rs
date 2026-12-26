//! What one run records. Pure: gathering the facts is the caller's, and keeping
//! them is the local history's.

use std::path::PathBuf;
use std::time::SystemTime;

use super::documents::{
    CommandName, CommitId, Conversation, DiffFacts, DiffFile, FilePath, PatchRetention,
    RuleOutcome, RuleSet,
};
use crate::domain::labels::Labels;
use crate::domain::report::Report;
use crate::io::configfs::SourceKey;

/// Where in a hosted repository a run ran.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Position {
    /// The run's directory inside the repository; `None` at its root.
    pub directory: Option<FilePath>,
    /// The commit checked out.
    pub commit: Option<CommitId>,
    /// The newest commit on that line the fetched `origin` holds.
    pub held: Option<CommitId>,
}

/// The change a run judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgedDiff {
    /// The commit it is taken from.
    pub base: Option<CommitId>,
    /// The commit judged, `None` for the working tree.
    pub head: Option<CommitId>,
    /// Each file judged, with its unified diff.
    pub files: Vec<(FilePath, String)>,
}

impl JudgedDiff {
    /// The whole patch, file after file.
    pub fn patch(&self) -> String {
        self.files.iter().map(|(_, text)| text.as_str()).collect()
    }

    /// The facts of it, without its text.
    pub fn facts(&self, patch: PatchRetention) -> DiffFacts {
        DiffFacts {
            base: self.base.clone(),
            head: self.head.clone(),
            base_url: None,
            head_url: None,
            compare_url: None,
            files: self
                .files
                .iter()
                .map(|(path, text)| {
                    let (added, removed) = line_counts(text).unzip();
                    DiffFile {
                        path: path.clone(),
                        added,
                        removed,
                    }
                })
                .collect(),
            patch,
        }
    }
}

/// The lines a unified diff adds and removes, `None` for a binary file's.
fn line_counts(diff: &str) -> Option<(u64, u64)> {
    let (mut added, mut removed, mut in_hunk) = (0, 0, false);
    for line in diff.lines() {
        if line.starts_with("@@") {
            in_hunk = true;
        } else if line.starts_with("diff --git ") {
            in_hunk = false;
        } else if !in_hunk {
            if line.starts_with("Binary files ") || line == "GIT binary patch" {
                return None;
            }
        } else if line.starts_with('+') {
            added += 1;
        } else if line.starts_with('-') {
            removed += 1;
        }
    }
    Some((added, removed))
}

/// Everything one run records.
#[derive(Debug, Clone)]
pub struct Recording {
    /// When it ended.
    pub at: SystemTime,
    pub command: CommandName,
    /// The absolute directory it ran in.
    pub directory: PathBuf,
    pub exit_code: i32,
    /// The configs and plugins it read, as `llmlint history` lists them.
    pub config_files: Vec<SourceKey>,
    pub labels: Labels,
    pub harness_labels: Labels,
    pub report: Report,
    /// Every rule its configs declare, and the repository they judge.
    pub rule_set: RuleSet,
    /// `None` outside a repository.
    pub position: Option<Position>,
    /// `None` when it judged whole files.
    pub diff: Option<JudgedDiff>,
    /// One for each rule selected.
    pub outcomes: Vec<RuleOutcome>,
    pub conversations: Vec<Conversation>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_of_changed_lines_and_not_of_headers() {
        let diff =
            "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n ctx\n-- old\n+++ new\n+more\n";
        assert_eq!(line_counts(diff), Some((2, 1)));
        let binary = "diff --git a/x b/x\nBinary files a/x and b/x differ\n";
        assert_eq!(line_counts(binary), None);
    }
}
