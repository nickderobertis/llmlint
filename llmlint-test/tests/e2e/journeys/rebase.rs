//! Step 1 before any model turn: a case whose commit was rebased, reordered,
//! dropped by a shallow clone, hand-edited or is a merge is refused, naming
//! what moved and what to do; `register` refuses the same commits.

use serde_json::Value;

use super::basics::two_commits;
use crate::support::*;

/// Register the root, `feat: add b` and `feat: add c`, then swap the last two
/// (as an interactive rebase reordering them would). Returns the sandbox and
/// the rewritten `add b` and its new parent.
fn swapped() -> (Sandbox, String, String) {
    let (s, _, _) = two_commits();
    s.write("src/other.rs", "fn c() {}\n");
    s.commit("feat: add c");
    for rev in ["HEAD~2", "HEAD~1", "HEAD"] {
        let (code, out) = s.json(&["register", rev]);
        assert_eq!(code, 0, "{out:#}");
    }
    let (b, c) = (s.sha("HEAD~1"), s.sha("HEAD"));
    s.git(&["reset", "-q", "--hard", "HEAD~2"]);
    s.git(&["cherry-pick", &c]);
    s.git(&["cherry-pick", &b]);
    let (new_b, new_parent) = (s.sha("HEAD"), s.sha("HEAD~1"));
    (s, new_b, new_parent)
}

fn refusal<'a>(report: &'a Value, name: &str) -> (&'a str, &'a str) {
    let case = case(report, name);
    assert_eq!(case["status"], "refused", "{case:#}");
    (
        case["refusal"]["kind"].as_str().unwrap(),
        case["refusal"]["message"].as_str().unwrap(),
    )
}

#[test]
fn a_reordered_commit_is_no_longer_in_history_and_its_counterpart_is_named() {
    let (s, new_b, new_parent) = swapped();
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 1, "{report:#}");
    let (kind, message) = refusal(&report, "feat-add-b");
    assert_eq!(kind, "not-in-history");
    assert!(
        message.contains("no longer part of the checkout's history"),
        "{message}"
    );
    assert!(
        message.contains(&format!("{new_b} (parent {new_parent})")),
        "{message}"
    );
    // The root, outside the rewritten range, still holds.
    assert_eq!(
        case(&report, "chore-start")["status"],
        "ready",
        "{report:#}"
    );
    assert!(s.judge_calls().is_empty());
}

#[test]
fn in_a_fresh_clone_the_rewritten_commit_is_missing_and_called_a_rewrite() {
    let (s, new_b, new_parent) = swapped();
    let fresh = s.base().join("fresh");
    git_in(
        s.base(),
        &[
            "clone",
            "-q",
            &format!("file://{}", s.root().display()),
            "fresh",
        ],
    );
    std::fs::create_dir_all(fresh.join("llmlint-tests")).unwrap();
    std::fs::copy(
        s.root().join("llmlint-tests/cases.yaml"),
        fresh.join("llmlint-tests/cases.yaml"),
    )
    .unwrap();
    let out = s
        .cmd_in(&fresh, &["check", "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(code(&out), 1, "{out:?}");
    let report = parse(&out);
    let (kind, message) = refusal(&report, "feat-add-b");
    assert_eq!(kind, "commit-missing");
    assert!(message.contains("history was rewritten"), "{message}");
    assert!(
        message.contains(&format!("{new_b} (parent {new_parent})")),
        "{message}"
    );
    assert_eq!(case(&report, "chore-start")["status"], "ready");
}

#[test]
fn in_a_shallow_clone_missing_history_is_asked_for_never_called_a_rewrite() {
    let (s, _, _) = two_commits();
    s.write("src/other.rs", "fn c() {}\n");
    s.commit("feat: add c");
    for rev in ["HEAD~1", "HEAD"] {
        assert_eq!(s.json(&["register", rev]).0, 0);
    }
    let shallow = s.base().join("shallow");
    git_in(
        s.base(),
        &[
            "clone",
            "-q",
            "--depth",
            "1",
            &format!("file://{}", s.root().display()),
            "shallow",
        ],
    );
    std::fs::create_dir_all(shallow.join("llmlint-tests")).unwrap();
    std::fs::copy(
        s.root().join("llmlint-tests/cases.yaml"),
        shallow.join("llmlint-tests/cases.yaml"),
    )
    .unwrap();
    let out = s
        .cmd_in(&shallow, &["check", "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(code(&out), 1, "{out:?}");
    let report = parse(&out);
    for name in ["feat-add-b", "feat-add-c"] {
        let (kind, message) = refusal(&report, name);
        assert_eq!(kind, "history-missing", "{name}: {message}");
        assert!(message.contains("git fetch --deepen"), "{message}");
        assert!(!message.contains("rewritten"), "{message}");
    }
    // Registering a commit the shallow clone dropped asks for history too.
    let first = s.sha("HEAD~2");
    let out = s
        .cmd_in(&shallow, &["register", &first, "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(code(&out), 1, "{out:?}");
    let refused = &parse(&out)["refusal"];
    assert_eq!(refused["kind"], "history-missing", "{refused}");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("git fetch --deepen"),
        "{refused}"
    );
}

#[test]
fn a_hand_edited_base_is_refused_naming_the_stored_base_and_the_actual_parent() {
    let (s, root, second) = two_commits();
    s.write("src/other.rs", "fn c() {}\n");
    let third = s.commit("feat: add c");
    s.cases(&format!(
        "  - name: edited\n    commit: {third}\n    base: {root}\n"
    ));
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 1);
    let (kind, message) = refusal(&report, "edited");
    assert_eq!(kind, "base-mismatch");
    assert!(
        message.contains(&format!("the stored base is {root}")),
        "{message}"
    );
    assert!(
        message.contains(&format!("actual parent is {second}")),
        "{message}"
    );
    // A null base on a commit with a parent is a mismatch too.
    s.cases(&format!(
        "  - name: edited\n    commit: {third}\n    base: null\n"
    ));
    let (_, report) = s.json(&["check"]);
    let (kind, message) = refusal(&report, "edited");
    assert_eq!(kind, "base-mismatch");
    assert!(message.contains("null (a root commit)"), "{message}");
}

#[test]
fn a_merge_commit_is_refused_by_register_and_by_run() {
    let (s, _, _) = two_commits();
    s.git(&["checkout", "-q", "-b", "side", "HEAD~1"]);
    s.write("src/side.rs", "fn side() {}\n");
    s.commit("feat: side");
    s.git(&["checkout", "-q", "main"]);
    s.git(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    let merge = s.sha("HEAD");
    let (code, out) = s.json(&["register", "HEAD"]);
    assert_eq!(code, 1, "{out:#}");
    assert_eq!(out["refusal"]["kind"], "merge-commit");
    assert!(out["refusal"]["message"]
        .as_str()
        .unwrap()
        .contains("register the commit that brought"));
    assert!(
        !s.root().join("llmlint-tests/cases.yaml").exists(),
        "nothing registered"
    );

    let parent = s.sha("HEAD~1");
    s.cases(&format!(
        "  - name: merged\n    commit: {merge}\n    base: {parent}\n"
    ));
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1);
    assert_eq!(refusal(&report, "merged").0, "merge-commit");
    assert!(s.judge_calls().is_empty());
}

#[test]
fn register_refuses_a_commit_outside_the_checkouts_history_or_none_at_all() {
    let (s, _, _) = two_commits();
    s.git(&["checkout", "-q", "-b", "side"]);
    s.write("src/side.rs", "fn side() {}\n");
    s.commit("feat: side");
    s.git(&["checkout", "-q", "main"]);
    let (code, out) = s.json(&["register", "side"]);
    assert_eq!(code, 1, "{out:#}");
    assert_eq!(out["refusal"]["kind"], "not-in-history");
    let (code, out) = s.json(&["register", "no-such-rev"]);
    assert_eq!(code, 1, "{out:#}");
    assert_eq!(out["refusal"]["kind"], "not-a-commit");
    // The human form names it on stderr.
    let out = s.cmd(&["register", "side"]).output().unwrap();
    assert_eq!(code_of(&out), 1);
    assert!(
        stderr(&out).contains("no longer part of the checkout's history"),
        "{out:?}"
    );
}

fn code_of(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

#[test]
fn without_a_subject_or_a_match_no_counterpart_is_named() {
    let (s, _, _) = swapped();
    let text = std::fs::read_to_string(s.root().join("llmlint-tests/cases.yaml")).unwrap();
    // One case loses its subject; another's no longer matches any commit.
    let text = text
        .replace("subject: 'feat: add b'", "")
        .replace("subject: \"feat: add b\"", "")
        .replace("feat: add c", "feat: something else");
    std::fs::write(s.root().join("llmlint-tests/cases.yaml"), &text).unwrap();
    let (_, report) = s.json(&["check"]);
    for name in ["feat-add-b", "feat-add-c"] {
        let (kind, message) = refusal(&report, name);
        assert_eq!(kind, "not-in-history", "{text}");
        assert!(
            !message.contains("counterpart"),
            "{name}: {message}\n{text}"
        );
    }
}
