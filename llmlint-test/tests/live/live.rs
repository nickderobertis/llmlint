//! llmlint-test's live tier. The paid journeys are `#[ignore]`d, so the gate's
//! offline `test` target compiles them and runs only the input checks; the
//! `live` target (`--ignored`) runs them, and a missing credential fails it by
//! name rather than passing with nothing proved.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The credentials a live run can authenticate a harness with, one of which
/// must be set: a token or key, or `CLAUDE_CONFIG_DIR`, a Claude Code config
/// directory holding a login (as on a developer's machine). A set one that
/// does not authenticate fails the run hard, at the harness.
const CREDENTIALS: &[&str] = &[
    "CLAUDE_CODE_OAUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
    "CLAUDE_CONFIG_DIR",
];

/// The first credential `get` reports as set and non-empty, or an error naming
/// every one it looked for.
fn credential(get: impl Fn(&str) -> Option<String>) -> Result<&'static str, String> {
    CREDENTIALS
        .iter()
        .copied()
        .find(|name| get(name).is_some_and(|v| !v.is_empty()))
        .ok_or_else(|| {
            format!(
                "the live tier needs a harness credential; set one of {}",
                CREDENTIALS.join(", ")
            )
        })
}

fn built(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary knows its own path");
    let dir = exe
        .parent()
        .and_then(|deps| deps.parent())
        .expect("a test binary sits in <target>/<profile>/deps");
    dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

#[test]
fn a_missing_or_empty_credential_is_refused_naming_each_one() {
    let err = credential(|_| None).unwrap_err();
    for name in CREDENTIALS {
        assert!(err.contains(name), "{err}");
    }
    assert!(credential(|_| Some(String::new())).is_err());
    assert_eq!(
        credential(|n| (n == "OPENAI_API_KEY").then(|| "k".to_string())),
        Ok("OPENAI_API_KEY")
    );
}

/// Run git in `dir`, panicking with its stderr on failure.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(dir: &Path, rel: &str, text: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
    std::fs::write(path, text).expect("write");
}

/// One planted violation, judged for real: a commit that adds an `unwrap()`
/// under a rule forbidding it. llmlint's judge must fail the rule, and
/// llmlint-test's own judge must find that llmlint's rationale names the
/// planted call. The report is printed for the record.
#[test]
#[ignore = "paid live tier: run by the llmlint-test-live project's `live` target"]
fn a_planted_violation_is_caught_by_the_real_judge_and_explained() {
    credential(|n| std::env::var(n).ok()).unwrap_or_else(|e| panic!("{e}"));
    let dir = tempfile::TempDir::new().expect("a temp dir");
    let repo = dir.path();
    git(repo, &["init", "-q", "-b", "main"]);
    git(repo, &["config", "user.email", "live@example.com"]);
    git(repo, &["config", "user.name", "live"]);
    git(repo, &["config", "commit.gpgsign", "false"]);
    write(
        repo,
        "llmlint.yml",
        "version: 1\nfiles:\n  include: [\"src/**\"]\nrationales: true\nagents:\n  \
         judge:\n    harness: claude-code\nrules:\n  - name: no_unwrap\n    agent: judge\n    description: \"Library code never calls `unwrap()` or \
         `expect()`; it returns errors to the caller. Fails when the change adds such a call \
         under src/.\"\n",
    );
    write(
        repo,
        "AGENTS.md",
        "Return errors; never panic in library code.\n",
    );
    write(
        repo,
        "src/lib.rs",
        "pub fn double(x: i32) -> i32 {\n    x * 2\n}\n",
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "chore: start"]);
    write(
        repo,
        "src/lib.rs",
        "pub fn double(x: i32) -> i32 {\n    x * 2\n}\n\n\
         pub fn parse_port(text: &str) -> u16 {\n    text.trim().parse().unwrap()\n}\n",
    );
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", "feat: parse a port"]);
    let commit = git(repo, &["rev-parse", "HEAD"]);
    let base = git(repo, &["rev-parse", "HEAD~1"]);
    write(
        repo,
        "llmlint-tests/cases.yaml",
        &format!(
            "schema_version: 1\ncases:\n  - name: planted-unwrap\n    commit: {commit}\n    \
             base: {base}\n    expect:\n      - {{ rule: no_unwrap, result: fail }}\n      \
             - {{ rule: no_unwrap, rationale: \"names the unwrap() call in parse_port\" }}\n"
        ),
    );
    let out = Command::new(built("llmlint-test"))
        .args(["run", "--format", "json"])
        .current_dir(repo)
        .env("LLMLINT_TEST_LLMLINT__BIN", built("llmlint"))
        // The real home, whose credentials it judges with, is also a person's own
        // history.
        .env("LLMLINT_TEST_HISTORY__ENABLED", "false")
        .output()
        .expect("llmlint-test runs");
    let report = String::from_utf8_lossy(&out.stdout);
    println!("{report}");
    eprintln!("{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(0), "the case passes: {report}");
    let report: serde_json::Value = serde_json::from_str(&report).expect("a JSON report");
    let case = &report["cases"][0];
    assert_eq!(case["status"], "passed", "{case:#}");
    assert_eq!(case["expectations"][0]["actual"], "fail", "{case:#}");
    assert_eq!(case["expectations"][1]["outcome"], "met", "{case:#}");
}
