//! The command surface: exit codes, `--deny-warnings`, `check` making no
//! model turn, case filters, parallel runs matching serial ones, settings
//! precedence across layers, `schema`, an llmlint too old, and the warnings
//! llmlint raises for ignores naming rules today's configs do not declare.

use serde_json::Value;

use super::basics::two_commits;
use crate::support::*;

/// Drop what differs between two equal runs: seconds.
pub fn without_timings(mut value: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                for key in ["timings", "seconds", "setup_seconds"] {
                    map.remove(key);
                }
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut value);
    value
}

/// Four cases over one history: `pass`, `fail`, `warned` (a file with no
/// historical place) and `refused` (an expectation on an undeclared rule).
pub fn four_cases() -> Sandbox {
    let (s, root, second) = two_commits();
    s.write("src/other.rs", "fn c() {}\n");
    let third = s.commit("feat: add c");
    s.write("newdir/AGENTS.md", "New rules.\n");
    s.commit("docs: newdir rules");
    s.cases(&format!(
        "{}{}{}{}",
        case_yaml(
            &s,
            "pass",
            &second,
            "    expect:\n      - { rule: r, result: pass }\n"
        ),
        case_yaml(
            &s,
            "fail",
            &third,
            "    expect:\n      - { rule: r, result: fail }\n"
        ),
        case_yaml(
            &s,
            "warned",
            &root,
            "    expect:\n      - { rule: r, relevant: true }\n"
        ),
        case_yaml(
            &s,
            "refused",
            &third,
            "    expect:\n      - { rule: gone, result: pass }\n"
        ),
    ));
    s.verdicts(r#"{"r": true}"#);
    s
}

#[test]
fn exit_codes_say_passed_failed_or_refused_and_usage_errors() {
    let s = four_cases();
    for (filter, want) in [("pass", 0), ("fail", 1), ("refused", 1), ("warned", 0)] {
        let (code, report) = s.json(&["run", filter]);
        assert_eq!(code, want, "{filter}: {report:#}");
        assert_eq!(report["ok"], want == 0);
    }
    let (denied, report) = s.json(&["run", "warned", "--deny-warnings"]);
    assert_eq!(denied, 1, "{report:#}");
    // The root commit both adds the config and predates `newdir/`.
    assert_eq!(report["summary"]["warnings"], 2);

    // Usage, settings and case-file errors are 2, naming what is wrong.
    for (args, says) in [
        (&["run", "nope"][..], "case filter \"nope\" selects no case; the suite's cases are: pass, fail, warned, refused"),
        (&["run", "--set", "no.such=1"][..], "setting no.such: no such setting"),
        (&["run", "--set", "max_parallel=0"][..], "max_parallel: must be at least 1"),
        (&["run", "--config", "missing.yaml"][..], "missing.yaml: no such settings file"),
    ] {
        let out = s.cmd(args).output().unwrap();
        assert_eq!(code(&out), 2, "{args:?}: {out:?}");
        assert!(stderr(&out).contains(says), "{args:?}: {}", stderr(&out));
    }
    s.write(
        "llmlint-tests/bad.yaml",
        "schema_version: 1\ncases:\n  - { name: x, commit: abc, base: null }\n",
    );
    let out = s.cmd(&["check"]).output().unwrap();
    assert_eq!(code(&out), 2, "{out:?}");
    assert!(
        stderr(&out).contains("commit \"abc\" is not a full commit id"),
        "{out:?}"
    );
    s.write("llmlint-tests/bad.yaml", "schema_version: 2\ncases: []\n");
    let out = s.cmd(&["check"]).output().unwrap();
    assert!(
        stderr(&out).contains("schema_version is 2; only 1 exists"),
        "{out:?}"
    );
}

#[test]
fn check_validates_and_prepares_every_case_without_a_model_turn() {
    let s = four_cases();
    let (code, report) = s.json(&["check"]);
    assert_eq!(code, 1, "the refused case fails check too: {report:#}");
    assert!(s.judge_calls().is_empty(), "{:?}", s.judge_calls());
    assert!(s.prompts().is_empty());
    let pass = case(&report, "pass");
    assert_eq!(pass["status"], "ready");
    assert_eq!(pass["expectations"][0]["outcome"], "unchecked");
    assert_eq!(placed_at(pass, "AGENTS.md").as_deref(), Some("AGENTS.md"));
    assert_eq!(
        warning_keys(case(&report, "warned")),
        [
            "instruction-not-placed:newdir/AGENTS.md",
            "config-changed:llmlint.yml"
        ]
    );
    // Per-phase seconds for every prepared case.
    let timings = &pass["timings"];
    for phase in [
        "validate", "open", "follow", "place", "apply", "close", "total",
    ] {
        assert!(timings[phase].as_f64().is_some(), "{phase}: {timings}");
    }
    assert_eq!(timings["lint"], 0.0);
    assert_eq!(timings["judge"], 0.0);

    // The human report says it plainly.
    let out = s.cmd(&["check"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("ready pass"), "{text}");
    assert!(text.contains("REFUSED refused"), "{text}");
    assert!(
        text.contains("warning [instruction-not-placed:newdir/AGENTS.md]"),
        "{text}"
    );
    assert!(text.contains("4 case(s): 3 ready, 1 refused"), "{text}");
}

#[test]
fn filters_select_cases_by_name_or_glob() {
    let s = four_cases();
    let names = |report: &Value| -> Vec<String> {
        report["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap().to_string())
            .collect()
    };
    let (_, report) = s.json(&["check", "pass"]);
    assert_eq!(names(&report), ["pass"]);
    let (_, report) = s.json(&["check", "*a*", "refused"]);
    assert_eq!(names(&report), ["pass", "fail", "warned", "refused"]);
    let (_, report) = s.json(&["check", "f*"]);
    assert_eq!(names(&report), ["fail"]);
}

#[test]
fn a_parallel_run_reports_what_a_serial_run_does() {
    let s = four_cases();
    let (code, serial) = s.json(&["run", "--set", "max_parallel=1"]);
    assert_eq!(code, 1);
    let (_, parallel) = s.json_env(&["run"], &[("LLMLINT_TEST_MAX_PARALLEL", "4")]);
    assert_eq!(without_timings(serial), without_timings(parallel));
}

#[test]
fn settings_resolve_cli_over_environment_over_file_over_default() {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "add-b", &second, ""));
    s.write(
        "llmlint-test.yaml",
        "schema_version: 1\nllmlint:\n  bin: from-the-file\n",
    );
    let real = built("llmlint");
    let real = real.to_str().unwrap();
    let run = |env: Option<&str>, set: Option<&str>| {
        let mut args = vec!["check"];
        let assignment = set.map(|v| format!("llmlint.bin={v}"));
        if let Some(a) = &assignment {
            args.extend(["--set", a.as_str()]);
        }
        let mut cmd = s.cmd(&args);
        match env {
            Some(value) => cmd.env("LLMLINT_TEST_LLMLINT__BIN", value),
            None => cmd.env_remove("LLMLINT_TEST_LLMLINT__BIN"),
        };
        cmd.output().unwrap()
    };
    let out = run(Some("from-the-env"), Some(real));
    assert_eq!(code(&out), 0, "--set wins: {out:?}");
    let out = run(Some("from-the-env"), None);
    assert!(
        stderr(&out).contains("(from-the-env)"),
        "the environment wins: {out:?}"
    );
    let out = run(None, None);
    assert!(
        stderr(&out).contains("(from-the-file)"),
        "the file wins: {out:?}"
    );
    s.remove("llmlint-test.yaml");
    let out = run(None, None);
    // The default, `llmlint` on PATH: absent, or some installed release.
    assert!(stderr(&out).contains("(llmlint)"), "the default: {out:?}");
}

#[test]
fn schema_prints_the_committed_schemas() {
    let s = Sandbox::new();
    for (target, file) in [
        ("config", "llmlint-test.schema.json"),
        ("case", "llmlint-test-case.schema.json"),
    ] {
        let out = s.cmd(&["schema", target]).output().unwrap();
        assert_eq!(code(&out), 0, "{out:?}");
        let committed = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../schemas")
                .join(file),
        )
        .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), committed, "{target}");
    }
}

#[cfg(unix)]
#[test]
fn an_llmlint_too_old_is_refused_naming_its_version_and_what_it_lacks() {
    use std::os::unix::fs::PermissionsExt;
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(&s, "add-b", &second, ""));
    let old = s.base().join("old-llmlint");
    std::fs::write(
        &old,
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'llmlint 0.4.12'; exit 0; fi\n\
         echo 'Usage: llmlint lint [--diff] [--diff-base <REF>]'\n",
    )
    .unwrap();
    std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = s
        .cmd(&["run"])
        .env("LLMLINT_TEST_LLMLINT__BIN", &old)
        .output()
        .unwrap();
    assert_eq!(code(&out), 2, "{out:?}");
    let err = stderr(&out);
    assert!(err.contains("llmlint 0.4.12"), "{err}");
    assert!(
        err.contains("is too old for llmlint-test: it lacks `lint --unknown-rule-ignores`"),
        "{err}"
    );
    assert!(s.judge_calls().is_empty());
}

#[test]
fn an_ignore_naming_a_rule_no_config_declares_warns_until_acknowledged() {
    let (s, _, _) = two_commits();
    s.write(
        "src/lib.rs",
        "fn a() {}\nfn b() {}\n// llmlint: ignore[retired_rule] written under the old rules\nfn c() {}\n",
    );
    let commit = s.commit("feat: add c");
    s.cases(&case_yaml(
        &s,
        "add-c",
        &commit,
        "    expect:\n      - { rule: r, result: pass }\n",
    ));
    s.verdicts(r#"{"r": true}"#);
    let (code, report) = s.json(&["run", "--deny-warnings"]);
    assert_eq!(code, 1, "{report:#}");
    let case = case(&report, "add-c");
    assert_eq!(case["status"], "passed", "{case:#}");
    assert_eq!(
        warning_keys(case),
        ["unknown-rule-ignore:src/lib.rs:retired_rule"]
    );
    let message = case["warnings"][0]["message"].as_str().unwrap();
    assert!(
        message.contains("src/lib.rs:3 ignores rule \"retired_rule\""),
        "{message}"
    );

    s.write(
        "llmlint-test.yaml",
        "acknowledge: [\"unknown-rule-ignore:src/lib.rs:retired_rule\"]\n",
    );
    let (code, report) = s.json(&["run", "--deny-warnings"]);
    assert_eq!(code, 0, "{report:#}");
    assert_eq!(report["summary"]["acknowledged"], 1);
}
