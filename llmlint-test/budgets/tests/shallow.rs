//! The advice `measure-check` gives when the suite was not prepared: how to
//! bring in a shallow clone's missing history, and nothing of the kind where the
//! clone is not shallow. A report as `llmlint-test check` prints it stands in for
//! the check, so no llmlint is built or run.
// `cat` prints the report.
#![cfg(unix)]

use std::path::Path;
use std::process::{Command, Output};

fn git(dir: &Path, args: &[&str]) {
    let mut cmd = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(&name);
        }
    }
    let out = cmd.args(args).current_dir(dir).output().expect("git runs");
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

#[test]
fn an_unprepared_suite_is_told_how_to_deepen_only_a_shallow_clone() {
    let temp = tempfile::tempdir().unwrap();
    let full = temp.path().join("full");
    std::fs::create_dir(&full).unwrap();
    git(&full, &["init", "-q", "-b", "main"]);
    for message in ["chore: start", "feat: more"] {
        let identity = ["-c", "user.email=e2e@example.com", "-c", "user.name=e2e"];
        let commit = ["commit", "-q", "--allow-empty", "-m", message];
        git(&full, &[&identity[..], &commit[..]].concat());
    }
    let url = format!("file://{}", full.display());
    git(
        temp.path(),
        &["clone", "-q", "--depth", "1", &url, "shallow"],
    );
    let report = temp.path().join("report.json");
    let check = llmlint_test::SuiteReport::new(
        llmlint_test::report::Mode::Check,
        serde_json::from_value(serde_json::json!("llmlint 0.4.24")).unwrap(),
        Vec::new(),
        false,
        0.0,
        0.0,
    );
    std::fs::write(&report, serde_json::to_vec(&check).unwrap()).unwrap();
    let measure = |dir: &Path| -> Output {
        Command::new(env!("CARGO_BIN_EXE_measure-check"))
            .arg("cat")
            .arg(&report)
            .current_dir(dir)
            .output()
            .unwrap()
    };

    let out = measure(&temp.path().join("shallow"));
    let message = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{message}");
    for part in [
        "it selected no case. ",
        "git fetch --deepen",
        "git fetch --unshallow",
        "Then measure again",
    ] {
        assert!(message.contains(part), "{part}: {message}");
    }

    let out = measure(&full);
    let message = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{message}");
    assert!(message.ends_with("it selected no case\n"), "{message}");

    // Outside any repository the advice cannot be had, which is said beside
    // what went wrong rather than in place of it.
    let out = measure(temp.path());
    let message = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{message}");
    assert!(
        message.contains("it selected no case (and whether this is a shallow clone cannot be read"),
        "{message}"
    );
}
