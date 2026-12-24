//! The Rust SDK gives what the binary gives, on the same repository: the same
//! reports (pass, fail, warning, refused), the same registered cases and
//! refusals, the same schemas. Every other journey's `register`, `check` and
//! `run` is held to the same parity by `Sandbox::json` (support.rs); these
//! drive the SDK's own entry points (`Request::execute`, `register`,
//! `schema`) directly.

use llmlint_test::{Error, Options, RegisterRequest, Request, SchemaTarget, SuiteRequest};
use serde_json::Value;

use super::commands::four_cases;
use crate::support::*;

/// Give this test process the environment the binary gets (nextest runs each
/// test in its own process, so this reaches no other test).
pub fn wire_process(s: &Sandbox) {
    let mut probe = s.cmd(&[]);
    for (name, _) in std::env::vars_os() {
        let key = name.to_string_lossy().into_owned();
        let steers = ["LLMLINT_", "ONEHARNESS_", "GIT_"]
            .iter()
            .any(|p| key.starts_with(p));
        // Where the driven binaries were built is the test's, not the run's.
        if steers && key != DRIVEN_BIN_DIR {
            std::env::remove_var(&name);
        }
    }
    s.wire(&mut probe);
    for (key, value) in probe.get_envs() {
        if let Some(value) = value {
            std::env::set_var(key, value);
        }
    }
}

pub fn options(s: &Sandbox) -> Options {
    Options {
        cwd: Some(s.root()),
        ..Options::default()
    }
}

#[test]
fn the_sdk_reports_what_the_binary_reports() {
    let s = four_cases();
    wire_process(&s);
    for command in ["check", "run"] {
        let (code, cli) = s.json(&[command]);
        let request = SuiteRequest {
            options: options(&s),
            ..SuiteRequest::default()
        };
        let request = if command == "check" {
            Request::Check(request)
        } else {
            Request::Run(request)
        };
        let response = request.execute().expect("the SDK runs");
        assert_eq!(i32::from(response.exit_code()), code, "{command}");
        let sdk = serde_json::to_value(&response).unwrap();
        assert_eq!(without_timings(sdk), without_timings(cli), "{command}");
    }
}

#[test]
fn the_sdk_registers_and_refuses_what_the_binary_does() {
    let s = four_cases();
    wire_process(&s);
    let (code, cli) = s.json(&["register", "HEAD~1", "--file", "llmlint-tests/cli.yaml"]);
    assert_eq!(code, 0, "{cli:#}");
    let sdk = llmlint_test::register(&RegisterRequest {
        options: options(&s),
        commit: "HEAD~1".into(),
        pull_request: None,
        name: None,
        file: Some("llmlint-tests/sdk.yaml".into()),
    })
    .expect("registers");
    let mut sdk = serde_json::to_value(&sdk).unwrap();
    assert_eq!(sdk["file"], "llmlint-tests/sdk.yaml");
    sdk["file"] = cli["file"].clone();
    // The second registration of the commit gets a name of its own.
    let short = &cli["case"]["commit"].as_str().unwrap()[..12];
    assert_eq!(sdk["case"]["name"], format!("feat-add-c-{short}"));
    sdk["case"]["name"] = cli["case"]["name"].clone();
    assert_eq!(sdk, cli);

    let (code, cli) = s.json(&["register", "no-such-rev"]);
    assert_eq!(code, 1);
    let err = llmlint_test::register(&RegisterRequest {
        options: options(&s),
        commit: "no-such-rev".into(),
        pull_request: None,
        name: None,
        file: None,
    })
    .unwrap_err();
    let Error::Refused(refusal) = &err else {
        panic!("not a refusal: {err}")
    };
    assert_eq!(serde_json::to_value(refusal).unwrap(), cli["refusal"]);
    assert_eq!(err.exit_code(), 1);
}

#[test]
fn the_sdk_schemas_are_the_binarys() {
    let s = Sandbox::new();
    for (target, name) in [
        (SchemaTarget::Config, "config"),
        (SchemaTarget::Case, "case"),
    ] {
        let out = s.cmd(&["schema", name]).output().unwrap();
        let cli: Value = parse(&out);
        assert_eq!(llmlint_test::schema(target), cli, "{name}");
    }
}
