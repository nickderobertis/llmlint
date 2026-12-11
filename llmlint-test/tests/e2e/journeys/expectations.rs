//! `result`, `relevant` and `rationale` expectations: met, unmet with a
//! message naming what llmlint said, and the refusals decided before any
//! model turn.

use serde_json::json;

use super::basics::two_commits;
use crate::support::*;

fn with_cases(expect: &str) -> Sandbox {
    let (s, _, second) = two_commits();
    s.cases(&case_yaml(
        &s,
        "add-b",
        &second,
        &format!("    expect:\n{expect}"),
    ));
    s
}

#[test]
fn result_and_relevant_expectations_pass_and_fail_with_what_llmlint_said() {
    let s = with_cases(
        "      - { rule: r, result: pass }\n      - { rule: r, relevant: true }\n      \
         - { rule: scoped, relevant: false }\n      - { rule: scoped, result: pass }\n      \
         - { rule: r, result: fail }\n      - { rule: scoped, relevant: true }\n",
    );
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "b is one line"},
            "scoped": {"relevant": false, "holds": true, "rationale": "no docs"}}"#,
    );
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "a failed expectation fails the run: {report:#}");
    let case = case(&report, "add-b");
    assert_eq!(case["status"], "failed");
    let e = case["expectations"].as_array().unwrap();
    assert_eq!(
        e[0],
        json!({"rule": "r", "expected": {"result": "pass"}, "outcome": "met", "actual": "pass"})
    );
    assert_eq!(e[1]["outcome"], "met");
    assert_eq!(
        e[2],
        json!({"rule": "scoped", "expected": {"relevant": false}, "outcome": "met", "actual": "not_relevant"})
    );
    // A `result` on a rule llmlint did not judge fails, saying so.
    assert_eq!(e[3]["outcome"], "unmet");
    assert_eq!(
        e[3]["reason"],
        "rule \"scoped\" was not relevant to the commit's change (llmlint: not_relevant), so it \
         did not pass"
    );
    assert_eq!(e[4]["outcome"], "unmet");
    assert_eq!(
        e[4]["reason"],
        "expected rule \"r\" to fail, but it passed: b is one line"
    );
    assert_eq!(
        e[5]["reason"],
        "expected rule \"scoped\" to be relevant to the commit's change, but llmlint did not \
         judge it (not_relevant)"
    );

    // The human report names each unmet expectation and why.
    let out = s.cmd(&["run"]).output().unwrap();
    assert_eq!(code_of(&out), 1);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("FAIL add-b"), "{text}");
    assert!(text.contains("FAILED r: result: fail (llmlint: pass)\n      expected rule \"r\" to fail, but it passed: b is one line"), "{text}");
    assert!(text.contains("1 case(s): 0 passed, 1 failed"), "{text}");
}

fn code_of(out: &std::process::Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

#[test]
fn every_rationale_expectation_of_a_case_is_decided_in_one_judge_call() {
    let s = with_cases(
        "      - { rule: r, rationale: \"says b is too long\" }\n      \
         - { rule: scoped, rationale: \"mentions the docs\" }\n",
    );
    s.verdicts(
        r#"{"r": {"holds": false, "rationale": "b is far too long", "violations": []},
            "scoped": {"relevant": true, "holds": true, "rationale": "the docs are short"},
            "e1": {"reason": "it says b is too long", "met": true},
            "e2": {"reason": "it talks about length, not docs", "met": false}}"#,
    );
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    assert_eq!(s.rationale_judge_calls(), 1, "{:?}", s.judge_calls());
    let e = &case(&report, "add-b")["expectations"];
    assert_eq!(e[0]["outcome"], "met");
    assert_eq!(e[0]["reason"], "it says b is too long");
    assert_eq!(e[1]["outcome"], "unmet");
    assert_eq!(e[1]["reason"], "it talks about length, not docs");
    // The judge was asked about llmlint's own rationale for each rule.
    let prompt = s.prompts().last().unwrap()["prompt"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        prompt.contains(
            "## e1\nRule: r\nRationale:\nb is far too long\nExpectation:\nsays b is too long"
        ),
        "{prompt}"
    );
    assert!(prompt.contains("## e2\nRule: scoped"), "{prompt}");
}

#[test]
fn the_judge_settings_choose_the_rationale_judges_harness_and_model() {
    let s = with_cases("      - { rule: r, rationale: \"says b is too long\" }\n");
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "b is too long"},
            "e1": {"reason": "it does", "met": true}}"#,
    );
    let dump = s.base().join("judge-args.txt");
    let dump_env = [("LLMLINT_MOCK_DUMP_ARGS", dump.to_str().unwrap())];
    // The last oneharness call of a run is the rationale judge's.
    let judge_args = |settings: &str| {
        s.write("llmlint-test.yaml", settings);
        let (code, report) = s.json_env(&["run"], &dump_env);
        assert_eq!(code, 0, "{report:#}");
        let args: Vec<String> = std::fs::read_to_string(&dump)
            .expect("the judge's arguments")
            .lines()
            .map(str::to_string)
            .collect();
        assert!(
            args.iter().any(|a| a == "## e1"),
            "the rationale judge's call: {args:?}"
        );
        args
    };
    let after = |args: &[String], flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .map(|i| args[i + 1].clone())
    };

    // By default the judge runs on claude-code, and the harness picks the model.
    let args = judge_args("judge: {}\n");
    assert_eq!(
        after(&args, "--harness").as_deref(),
        Some("claude-code"),
        "{args:?}"
    );
    assert_eq!(after(&args, "--model"), None, "{args:?}");
    assert_eq!(
        after(&args, "--timeout").as_deref(),
        Some("300"),
        "{args:?}"
    );

    // A null harness lets oneharness choose; a model and a timeout reach the
    // judge.
    let args = judge_args("judge:\n  harness: null\n  model: judge-model\n  timeout_secs: 7\n");
    assert_eq!(after(&args, "--harness"), None, "{args:?}");
    assert_eq!(
        after(&args, "--model").as_deref(),
        Some("judge-model"),
        "{args:?}"
    );
    assert_eq!(after(&args, "--timeout").as_deref(), Some("7"), "{args:?}");

    // `judge.oneharness_bin` is the judge's own binary, apart from the one
    // llmlint runs: llmlint still lints through the mock, and the case errors
    // naming the judge's binary that cannot start.
    let (code, report) = s.json(&["run", "--set", "judge.oneharness_bin=no-such-oneharness"]);
    assert_eq!(code, 1, "{report:#}");
    let error = case(&report, "add-b")["error"].clone();
    assert!(
        error
            .as_str()
            .unwrap()
            .starts_with("cannot run oneharness (no-such-oneharness): "),
        "{error}"
    );
}

#[test]
fn a_rationale_expectation_with_rationales_off_is_refused_before_any_model_turn() {
    let s = with_cases("      - { rule: r, rationale: \"says b is too long\" }\n");
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace("version: 1\n", "version: 1\nrationales: false\n"),
    );
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    let refused = case(&report, "add-b");
    assert_eq!(refused["status"], "refused");
    assert_eq!(refused["refusal"]["kind"], "rationales-off");
    let message = refused["refusal"]["message"].as_str().unwrap();
    assert!(
        message.contains("`llmlint.args: [--rationales]`"),
        "{message}"
    );
    assert!(
        s.judge_calls().is_empty(),
        "no model turn: {:?}",
        s.judge_calls()
    );

    // The setting it names turns them on, and the case runs.
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "b is too long"},
            "e1": {"reason": "it does", "met": true}}"#,
    );
    let (code, report) = s.json(&["run", "--set", r#"llmlint.args=["--rationales"]"#]);
    assert_eq!(code, 0, "{report:#}");

    // A rule's own `rationale: false` wins over the run's setting.
    s.write(
        "llmlint.yml",
        &ROOT_CONFIG.replace(
            "description: \"Functions are small.\"",
            "description: \"Functions are small.\", rationale: false",
        ),
    );
    s.clear_logs();
    let (code, report) = s.json(&["run", "--set", r#"llmlint.args=["--rationales"]"#]);
    assert_eq!(code, 1, "{report:#}");
    let message = case(&report, "add-b")["refusal"]["message"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        message.contains("turns its own rationale off (`rationale: false`)"),
        "{message}"
    );
    assert!(s.judge_calls().is_empty());
}

#[test]
fn an_expectation_on_a_rule_no_config_declares_is_refused() {
    let s = with_cases("      - { rule: nope, result: pass }\n");
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    let case = case(&report, "add-b");
    assert_eq!(case["refusal"]["kind"], "unknown-rule");
    assert!(case["refusal"]["message"]
        .as_str()
        .unwrap()
        .contains("rule \"nope\""));
    assert!(s.judge_calls().is_empty());
}

/// A rule llmlint skips (no file it covers changed) or ignores (every file it
/// covers carries an `ignore-file` directive for it) was not judged: a
/// `relevant: false` on it is met, and a `result` on it fails, naming what
/// llmlint said.
#[test]
fn skipped_and_ignored_rules_are_not_relevant_and_fail_a_result() {
    // Assembled, so no scan of this source reads it as a directive.
    let directive = format!("// llmlint{} ignore-file[ign] generated code\n", ":");
    let config = format!(
        "{ROOT_CONFIG}  - {{ name: docs_only, description: \"Docs are short.\", files: {{ include: [\"docs/**\"] }} }}\n  \
         - {{ name: ign, description: \"No generated code.\", files: {{ include: [\"src/**\"] }} }}\n"
    );
    let s = Sandbox::new();
    s.write("llmlint.yml", &config)
        .write("src/lib.rs", &format!("{directive}fn a() {{}}\n"));
    s.commit("chore: start");
    s.write(
        "src/lib.rs",
        &format!("{directive}fn a() {{}}\nfn b() {{}}\n"),
    );
    let commit = s.commit("feat: add b");
    s.cases(&case_yaml(
        &s,
        "add-b",
        &commit,
        "    expect:\n      \
         - { rule: docs_only, relevant: false }\n      \
         - { rule: ign, relevant: false }\n      \
         - { rule: docs_only, result: pass }\n      \
         - { rule: ign, result: fail }\n      \
         - { rule: ign, relevant: true }\n",
    ));
    s.verdicts(r#"{"r": true, "scoped": {"relevant": false, "holds": true}}"#);
    let (code, report) = s.json(&["run"]);
    assert_eq!(code, 1, "{report:#}");
    let e = case(&report, "add-b")["expectations"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(
        e[0],
        json!({"rule": "docs_only", "expected": {"relevant": false}, "outcome": "met", "actual": "skipped"})
    );
    assert_eq!(
        e[1],
        json!({"rule": "ign", "expected": {"relevant": false}, "outcome": "met", "actual": "ignored"})
    );
    assert_eq!(e[2]["outcome"], "unmet");
    assert_eq!(
        e[2]["reason"],
        "rule \"docs_only\" was not relevant to the commit's change (llmlint: skipped), so it \
         did not pass"
    );
    assert_eq!(e[3]["outcome"], "unmet");
    assert_eq!(
        e[3]["reason"],
        "rule \"ign\" was not relevant to the commit's change (llmlint: ignored), so it did \
         not fail"
    );
    assert_eq!(
        e[4]["reason"],
        "expected rule \"ign\" to be relevant to the commit's change, but llmlint did not \
         judge it (ignored)"
    );
    // Neither was sent to llmlint's judge.
    for call in s.judge_calls() {
        assert!(
            !call.iter().any(|rule| rule == "docs_only" || rule == "ign"),
            "{call:?}"
        );
    }
}

// llmlint: ignore-block[e2e_not_mocked] the oneharness placed beside llmlint-test is the repository's mock-oneharness fixture, the double AGENTS.md makes the one thing the e2e suites stand in (the paid model boundary); what this journey proves is where the real built llmlint-test and llmlint look for it, which holds for any binary of that name, and the llmlint-test-packaging journey runs the real oneharness a wheel install brings
#[test]
fn a_oneharness_found_only_beside_llmlint_test_is_the_one_llmlint_runs() {
    let s = with_cases("      - { rule: r, rationale: \"says b is too long\" }\n");
    s.verdicts(
        r#"{"r": {"holds": true, "rationale": "b is too long"},
            "e1": {"reason": "it does", "met": true}}"#,
    );
    // A tool environment's layout: llmlint-test with oneharness beside it, and
    // a PATH (git's directory alone) holding neither. llmlint is named, so the
    // only oneharness either program can reach is the one beside llmlint-test.
    let exe = std::env::consts::EXE_SUFFIX;
    let git_only = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .find(|dir| dir.join(format!("git{exe}")).is_file())
        .expect("git is on PATH");
    let oneharness = format!("oneharness{exe}");
    for dir in [&git_only, built("llmlint").parent().unwrap()] {
        assert!(
            !dir.join(&oneharness).exists(),
            "{} holds a oneharness, so this journey cannot keep one out of reach",
            dir.display()
        );
    }
    let env = s.base().join("env");
    std::fs::create_dir_all(&env).unwrap();
    let copy = env.join(format!("llmlint-test{exe}"));
    std::fs::copy(built("llmlint-test"), &copy).unwrap();
    let run = || {
        let mut cmd = std::process::Command::new(&copy);
        cmd.args(["run", "--format", "json"]).current_dir(s.root());
        s.wire(&mut cmd);
        cmd.env_remove(llmlint_test::settings::env_name("judge.oneharness_bin"))
            .env_remove("LLMLINT_ONEHARNESS_BIN")
            .env("PATH", &git_only)
            .output()
            .unwrap()
    };
    let out = run();
    assert_eq!(code_of(&out), 2, "{out:?}");
    assert!(
        stderr(&out).contains("cannot find oneharness"),
        "a run with no oneharness names it: {out:?}"
    );

    std::fs::copy(built("llmlint-mock-oneharness"), env.join(&oneharness)).unwrap();
    s.clear_logs();
    let out = run();
    assert_eq!(code_of(&out), 0, "{out:?}");
    let report = parse(&out);
    let e = &case(&report, "add-b")["expectations"];
    assert_eq!(e[0]["outcome"], "met", "{report:#}");
    // llmlint judged the rule through it, and the rationale judge ran after.
    let calls = s.judge_calls();
    assert!(
        calls.len() >= 2,
        "llmlint's and the judge's calls: {calls:?}"
    );
    assert_eq!(s.rationale_judge_calls(), 1, "{calls:?}");
}
// llmlint: ignore-end[e2e_not_mocked]
