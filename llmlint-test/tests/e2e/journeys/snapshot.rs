//! A run leaves the user's checkout exactly as it was, and nothing behind in
//! temporary storage.

use std::collections::BTreeMap;
use std::path::Path;

use super::basics::two_commits;
use crate::support::*;

/// Everything a run could disturb: refs, HEAD, the index, the working tree
/// (every file's bytes, ignored ones included), config, worktrees, stashes
/// and the object count.
fn state(s: &Sandbox) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (key, args) in [
        ("refs", &["for-each-ref"][..]),
        ("head", &["rev-parse", "HEAD"][..]),
        ("symbolic-head", &["symbolic-ref", "HEAD"][..]),
        ("index", &["ls-files", "--stage"][..]),
        ("staged", &["diff", "--cached"][..]),
        (
            "status",
            &[
                "status",
                "--porcelain=v2",
                "--untracked-files=all",
                "--ignored",
            ][..],
        ),
        ("worktrees", &["worktree", "list", "--porcelain"][..]),
        ("stash", &["stash", "list"][..]),
        ("objects", &["count-objects", "-v"][..]),
    ] {
        out.insert(key.to_string(), s.git(args));
    }
    out.insert(
        "config".to_string(),
        std::fs::read_to_string(s.root().join(".git/config")).unwrap(),
    );
    files(&s.root(), &s.root(), &mut out);
    out
}

fn files(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if path.is_dir() {
            files(root, &path, out);
        } else {
            let bytes = std::fs::read(&path).unwrap();
            out.insert(
                format!("file:{}", path.strip_prefix(root).unwrap().display()),
                String::from_utf8_lossy(&bytes).into_owned(),
            );
        }
    }
}

/// A command, the mock's verdicts, extra environment, the exit code and the
/// case's status.
type Ending<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)], i32, &'a str);

#[test]
fn check_and_run_leave_the_checkout_untouched_and_temp_storage_empty() {
    let (s, first, second) = two_commits();
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    // An extra branch, at a commit other than HEAD's.
    s.git(&["branch", "user-feature", &first]);
    let branch = || s.git(&["rev-parse", "--verify", "refs/heads/user-feature"]);
    assert_eq!(branch().trim(), first);
    // A stash, a staged change, an unstaged change, an untracked and an
    // ignored file.
    s.write("src/lib.rs", "fn a() {}\nfn b() {}\nfn stashed() {}\n");
    s.git(&["stash", "push", "-q", "-m", "user's stash"]);
    s.write("staged.rs", "fn staged() {}\n");
    s.git(&["add", "staged.rs"]);
    s.write("AGENTS.md", "Keep functions small, edited.\n")
        .write("untracked.rs", "fn u() {}\n")
        .write(".gitignore", "ignored.log\n")
        .write("ignored.log", "log\n");

    let before = state(&s);
    assert!(
        before["refs"].contains(&format!("{first} commit\trefs/heads/user-feature")),
        "{}",
        before["refs"]
    );
    // A check, then runs that pass, fail (llmlint says the rule fails) and
    // error (llmlint's judge answers garbage).
    let endings: [Ending; 4] = [
        ("check", r#"{"r": true}"#, &[], 0, "ready"),
        ("run", r#"{"r": true}"#, &[], 0, "passed"),
        ("run", r#"{"r": false}"#, &[], 1, "failed"),
        (
            "run",
            r#"{"r": true}"#,
            &[("LLMLINT_MOCK_GARBAGE", "1")],
            1,
            "errored",
        ),
    ];
    for (command, verdicts, env, want, status) in endings {
        s.verdicts(verdicts);
        let (code, report) = s.json_env(&[command], env);
        let ending = format!("{command} {verdicts} {env:?}");
        assert_eq!(code, want, "{ending}: {report:#}");
        assert_eq!(case(&report, "add-b")["status"], status, "{ending}");
        let after = state(&s);
        for (key, value) in &before {
            assert_eq!(after.get(key), Some(value), "{ending} changed {key}");
        }
        assert_eq!(after.len(), before.len(), "{ending} added a file");
        assert_eq!(branch().trim(), first, "{ending} moved the extra branch");
        let left: Vec<_> = std::fs::read_dir(s.tmp())
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert!(
            left.is_empty(),
            "{ending} left {left:?} in the temporary directory"
        );
    }
    // The run judged the uncommitted AGENTS.md, from the working tree.
    assert_eq!(
        s.trees()[0]["files"]["AGENTS.md"],
        "Keep functions small, edited.\n"
    );
}

#[test]
fn a_case_that_errors_still_closes_its_snapshot() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    // llmlint's judge fails: the case errors, and the snapshot is closed.
    let (code, report) = s.json_env(&["run"], &[("LLMLINT_MOCK_GARBAGE", "1")]);
    assert_eq!(code, 1, "{report:#}");
    let case = case(&report, "add-b");
    assert_eq!(case["status"], "errored", "{case:#}");
    assert!(case["error"].as_str().unwrap().len() > 10, "{case:#}");
    let left: Vec<_> = std::fs::read_dir(s.tmp())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert!(left.is_empty(), "left {left:?} in the temporary directory");
}
