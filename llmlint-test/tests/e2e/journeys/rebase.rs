//! Step 1 before any model turn: a case whose commit was rebased, reordered,
//! dropped by a shallow clone, hand-edited or is a merge is refused, naming
//! what moved and what to do; `register` refuses the same commits.

use std::path::Path;

use serde_json::Value;

use super::basics::two_commits;
use super::commands::without_timings;
use crate::support::*;

/// Register the root, `feat: add b` and `feat: add c`, then swap the last two
/// with a real `git rebase -i` (its todo list reordered by a sequence editor).
/// Returns the sandbox and the rewritten `add b` and `add c`, newest first:
/// `add b` now sits on `add c`, and `add c` on the root.
fn swapped() -> (Sandbox, String, String) {
    let (s, _, _) = two_commits();
    s.write("src/other.rs", "fn c() {}\n");
    s.commit("feat: add c");
    for rev in ["HEAD~2", "HEAD~1", "HEAD"] {
        let (code, out) = s.json(&["register", rev]);
        assert_eq!(code, 0, "{out:#}");
    }
    let (old_b, old_c) = (s.sha("HEAD~1"), s.sha("HEAD"));
    let editor = s.base().join("swap-todo.sh");
    std::fs::write(
        &editor,
        "awk 'NR==1{a=$0;next} NR==2{print;print a;next} {print}' \"$1\" > \"$1.swap\" && mv \"$1.swap\" \"$1\"\n",
    )
    .unwrap();
    let editor = format!("sequence.editor=sh '{}'", editor.display());
    s.git(&["-c", &editor, "rebase", "-q", "-i", "HEAD~2"]);
    let (new_b, new_c) = (s.sha("HEAD"), s.sha("HEAD~1"));
    assert_eq!(s.git(&["log", "-1", "--format=%s", &new_b]), "feat: add b");
    assert_eq!(s.git(&["log", "-1", "--format=%s", &new_c]), "feat: add c");
    assert!(new_b != old_b && new_c != old_c, "the rebase rewrote both");
    (s, new_b, new_c)
}

fn refusal<'a>(report: &'a Value, name: &str) -> (&'a str, &'a str) {
    let case = case(report, name);
    assert_eq!(case["status"], "refused", "{case:#}");
    (
        case["refusal"]["kind"].as_str().unwrap(),
        case["refusal"]["message"].as_str().unwrap(),
    )
}

/// Each moved case (`add b` and `add c`, rewritten to `b` and `c`) is refused
/// in `dir` as `kind`, naming its counterpart and that counterpart's parent.
fn both_moved_refused(report: &Value, kind: &str, phrase: &str, dir: &Path, b: &str, c: &str) {
    let root = git_in(dir, &["rev-list", "--max-parents=0", "HEAD"]);
    for (name, counterpart, parent) in [("feat-add-b", b, c), ("feat-add-c", c, root.as_str())] {
        let (got, message) = refusal(report, name);
        assert_eq!(got, kind, "{name}: {message}");
        assert!(message.contains(phrase), "{name}: {message}");
        assert!(
            message.contains(&format!("{counterpart} (parent {parent})")),
            "{name}: {message}"
        );
    }
}

/// Judge calls a `run` of only the root case makes, from scratch.
fn root_case_calls(s: &Sandbox, dir: &Path) -> usize {
    s.clear_logs();
    let out = s
        .cmd_in(dir, &["run", "chore-start", "--format", "json"])
        .output()
        .unwrap();
    let report = parse(&out);
    assert_eq!(
        case(&report, "chore-start")["status"],
        "passed",
        "{report:#}"
    );
    let calls = s.judge_calls().len();
    assert!(calls > 0, "the root case was judged");
    s.clear_logs();
    calls
}

#[test]
fn a_reordered_commit_is_no_longer_in_history_and_its_counterpart_is_named() {
    let (s, new_b, new_c) = swapped();
    s.verdicts(r#"{"r": true}"#);
    for command in ["check", "run"] {
        s.clear_logs();
        let (code, report) = s.json(&[command]);
        assert_eq!(code, 1, "{command}: {report:#}");
        both_moved_refused(
            &report,
            "not-in-history",
            "no longer part of the checkout's history",
            &s.root(),
            &new_b,
            &new_c,
        );
        // The root, outside the rewritten range, still holds, and runs.
        let want = if command == "check" {
            "ready"
        } else {
            "passed"
        };
        assert_eq!(case(&report, "chore-start")["status"], want, "{report:#}");
        let calls = s.judge_calls().len();
        if command == "check" {
            assert_eq!(calls, 0, "check makes no judge call");
        } else {
            // Every call the run made was the root case's own.
            assert_eq!(calls, root_case_calls(&s, &s.root()), "{report:#}");
        }
    }

    // The SDK, on this same repository, refuses exactly what the binary did.
    super::sdk::wire_process(&s);
    let (_, cli) = s.json(&["check"]);
    let response = llmlint_test::Request::Check(llmlint_test::SuiteRequest {
        options: super::sdk::options(&s),
        ..llmlint_test::SuiteRequest::default()
    })
    .execute()
    .expect("the SDK runs");
    assert_eq!(i32::from(response.exit_code()), 1);
    let sdk = serde_json::to_value(&response).unwrap();
    assert_eq!(without_timings(sdk), without_timings(cli));
}

#[test]
fn in_a_fresh_clone_the_rewritten_commit_is_missing_and_called_a_rewrite() {
    let (s, new_b, new_c) = swapped();
    s.verdicts(r#"{"r": true}"#);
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
    // Only the case file and the rewritten repository remain: the original
    // clone, and every object of the old commits, are gone.
    std::fs::remove_dir_all(s.root()).unwrap();
    for command in ["check", "run"] {
        s.clear_logs();
        let out = s
            .cmd_in(&fresh, &[command, "--format", "json"])
            .output()
            .unwrap();
        assert_eq!(code(&out), 1, "{command}: {out:?}");
        let report = parse(&out);
        both_moved_refused(
            &report,
            "commit-missing",
            "history was rewritten",
            &fresh,
            &new_b,
            &new_c,
        );
        let want = if command == "check" {
            "ready"
        } else {
            "passed"
        };
        assert_eq!(case(&report, "chore-start")["status"], want, "{report:#}");
        let calls = s.judge_calls().len();
        if command == "check" {
            assert_eq!(calls, 0);
        } else {
            assert_eq!(calls, root_case_calls(&s, &fresh), "{report:#}");
        }
    }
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
