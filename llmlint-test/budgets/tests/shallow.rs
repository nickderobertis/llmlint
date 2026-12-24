//! The advice `measure-check` gives when the suite was not prepared: how to
//! bring in a shallow clone's missing history, and nothing of the kind where the
//! clone is not shallow. A report as `llmlint-test check` prints it stands in for
//! the check, so no llmlint is built or run.

use std::path::Path;
use std::process::{Command, Output};

/// `program`, run in `dir` with none of the ambient variables that steer git.
fn command(program: &str, dir: &Path) -> Command {
    let mut cmd = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(&name);
        }
    }
    cmd.current_dir(dir);
    cmd
}

fn git(dir: &Path, args: &[&str]) {
    let out = command("git", dir).args(args).output().expect("git runs");
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// `path` with `/` separators, as a URL and git's own shell read it on every
/// platform.
fn slashed(path: &Path) -> String {
    path.to_str().expect("a UTF-8 path").replace('\\', "/")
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
    // A Windows path starts with its drive, not the `/` a file URL needs.
    let url = format!("file:///{}", slashed(&full).trim_start_matches('/'));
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
    // Printed by an alias, which git runs in the shell it ships with: Windows
    // has no `cat` of its own.
    let print = format!("alias.print-report=!cat '{}'", slashed(&report));
    let measure = |dir: &Path| -> Output {
        command(env!("CARGO_BIN_EXE_measure-check"), dir)
            .args(["git", "-c", &print, "print-report"])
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
