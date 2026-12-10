//! llmlint-test's live tier. The paid journeys are `#[ignore]`d, so the gate's
//! offline `test` target compiles them and runs only the input checks; the
//! `live` target (`--ignored`) runs them, and a missing credential fails it by
//! name rather than passing with nothing proved.

use std::path::PathBuf;
use std::process::Command;

/// The credentials a live run can authenticate a harness with, one of which
/// must be set.
const CREDENTIALS: &[&str] = &[
    "CLAUDE_CODE_OAUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "OPENAI_API_KEY",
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

#[test]
#[ignore = "paid live tier: run by the llmlint-test-live project's `live` target"]
fn the_released_binary_runs_with_a_credential_present() {
    credential(|n| std::env::var(n).ok()).unwrap_or_else(|e| panic!("{e}"));
    let out = Command::new(built("llmlint-test"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}
